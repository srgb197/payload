#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod charts;
mod data;
mod ui;

use charts::AppTheme;
use data::{
    brain_dir, build_stats_for_profile, claude_projects_dir, codex_sessions_dir,
    load_snapshot_cache, load_store, save_snapshot_cache, scan_raw_sessions, ParsedTranscript,
    RawScan, StatsPayload,
};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use ui::PayloadApp;

#[cfg(windows)]
pub fn trim_working_set() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(
            h_process: isize,
            dw_minimum_working_set_size: usize,
            dw_maximum_working_set_size: usize,
        ) -> i32;
    }
    unsafe {
        let proc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = (img.width(), img.height());
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn spawn_watcher(
    ctx: egui::Context,
    shared_cache: Arc<Mutex<HashMap<String, ParsedTranscript>>>,
    shared_scan: Arc<Mutex<Arc<RawScan>>>,
    tx: mpsc::Sender<StatsPayload>,
    snapshot_sig: Option<(u64, usize, Option<String>)>,
) {
    thread::spawn(move || {
        // Immediate initial scan off the UI thread so window opens instantaneously
        let initial_scan = {
            let mut cache = shared_cache.lock().unwrap();
            let s = Arc::new(scan_raw_sessions(&mut cache));
            *shared_scan.lock().unwrap() = Arc::clone(&s);
            s
        };
        let store = load_store();
        let initial_payload =
            build_stats_for_profile(Some(&store.active_profile_id), &initial_scan, &store);
        let top_at = initial_payload
            .sessions
            .first()
            .map(|s| s.last_active_at.clone());
        let current_sig = (
            initial_payload.summary.lifetime_tokens,
            initial_payload.summary.total_sessions,
            top_at.clone(),
        );
        save_snapshot_cache(&initial_payload);

        let mut last_lifetime = Some(initial_payload.summary.lifetime_tokens);
        let mut last_sessions = Some(initial_payload.summary.total_sessions);
        let mut last_top_at = top_at;

        // Only push payload to UI if snapshot wasn't loaded or live data changed since last run
        if snapshot_sig.as_ref() != Some(&current_sig) {
            let _ = tx.send(initial_payload);
            ctx.request_repaint();
        }

        // Trim transient parse buffers from OS working set once initial scan completes
        drop(initial_scan);
        trim_working_set();

        let dirty = Arc::new(Mutex::new(false));
        let last_event = Arc::new(Mutex::new(Instant::now()));

        let dirty_cb = Arc::clone(&dirty);
        let last_cb = Arc::clone(&last_event);
        let mut _watcher: Option<RecommendedWatcher> = None;

        if let Ok(mut w) = RecommendedWatcher::new(
            move |res: Result<Event, notify::Error>| {
                if let Ok(ev) = res {
                    let touches_transcript = ev.paths.iter().any(|p| {
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        fname == "transcript.jsonl" || fname.ends_with(".jsonl")
                    });
                    if touches_transcript || ev.paths.is_empty() {
                        *dirty_cb.lock().unwrap() = true;
                        *last_cb.lock().unwrap() = Instant::now();
                    }
                }
            },
            Config::default(),
        ) {
            let bdir = brain_dir();
            if bdir.exists() {
                let _ = w.watch(&bdir, RecursiveMode::Recursive);
            }
            let cdir = claude_projects_dir();
            if cdir.exists() {
                let _ = w.watch(&cdir, RecursiveMode::Recursive);
            }
            let xdir = codex_sessions_dir();
            if xdir.exists() {
                let _ = w.watch(&xdir, RecursiveMode::Recursive);
            }
            _watcher = Some(w);
        }

        let mut last_poll = Instant::now();

        loop {
            thread::sleep(Duration::from_millis(500));
            let should_scan = {
                let mut d = dirty.lock().unwrap();
                let since_ev = last_event.lock().unwrap().elapsed();
                if *d && since_ev >= Duration::from_millis(450) {
                    *d = false;
                    true
                } else if last_poll.elapsed() >= Duration::from_secs(60) {
                    true
                } else {
                    false
                }
            };
            if !should_scan {
                continue;
            }
            last_poll = Instant::now();

            let scan = {
                let mut cache = shared_cache.lock().unwrap();
                let s = Arc::new(scan_raw_sessions(&mut cache));
                *shared_scan.lock().unwrap() = Arc::clone(&s);
                s
            };
            let store = load_store();
            let payload = build_stats_for_profile(Some(&store.active_profile_id), &scan, &store);
            let top_at = payload.sessions.first().map(|s| s.last_active_at.clone());
            let changed = last_lifetime != Some(payload.summary.lifetime_tokens)
                || last_sessions != Some(payload.summary.total_sessions)
                || last_top_at != top_at;

            if changed {
                last_lifetime = Some(payload.summary.lifetime_tokens);
                last_sessions = Some(payload.summary.total_sessions);
                last_top_at = top_at;
                save_snapshot_cache(&payload);
                let _ = tx.send(payload);
                ctx.request_repaint();
            }
        }
    });
}

fn main() -> eframe::Result<()> {
    let store = load_store();
    let empty_scan = Arc::new(RawScan::default());
    let (initial_stats, loaded_from_snapshot) = if let Some(snap) = load_snapshot_cache(&store) {
        (snap, true)
    } else {
        (
            build_stats_for_profile(Some(&store.active_profile_id), &empty_scan, &store),
            false,
        )
    };
    let snapshot_sig = if loaded_from_snapshot {
        Some((
            initial_stats.summary.lifetime_tokens,
            initial_stats.summary.total_sessions,
            initial_stats
                .sessions
                .first()
                .map(|s| s.last_active_at.clone()),
        ))
    } else {
        None
    };
    let initial_wide = store.wide_mode;
    let initial_theme = AppTheme::from_id(&store.theme);
    let initial_watched = store.watched_projects.clone();

    let shared_cache = Arc::new(Mutex::new(HashMap::new()));
    let shared_scan = Arc::new(Mutex::new(empty_scan));
    let (tx, rx) = mpsc::channel();

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1160.0, 820.0])
        .with_min_inner_size([900.0, 620.0])
        .with_title("Payload");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        depth_buffer: 0,
        stencil_buffer: 0,
        multisampling: 0,
        ..Default::default()
    };

    eframe::run_native(
        "Payload",
        options,
        Box::new(move |cc| {
            spawn_watcher(
                cc.egui_ctx.clone(),
                Arc::clone(&shared_cache),
                Arc::clone(&shared_scan),
                tx,
                snapshot_sig,
            );
            Ok(Box::new(PayloadApp::new(
                cc,
                shared_cache,
                shared_scan,
                rx,
                initial_stats,
                initial_wide,
                initial_theme,
                initial_watched,
                loaded_from_snapshot,
            )))
        }),
    )
}
