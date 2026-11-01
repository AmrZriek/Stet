//! Focused tests for the standalone OSD module: placement, dismissal sequencing and the
//! payload contract. No window, monitor or Tauri runtime is created here.

// The harness compiles the whole module but exercises only its pure seams.
#![allow(dead_code)]

#[path = "../src/osd.rs"]
mod osd;

use osd::{OsdKind, Sequence};
use tauri::{LogicalSize, PhysicalPosition, PhysicalRect, PhysicalSize};

fn work_area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
    PhysicalRect {
        position: PhysicalPosition::new(x, y),
        size: PhysicalSize::new(width, height),
    }
}

#[test]
fn short_messages_are_centered_above_the_bottom_gap() {
    let placement = osd::placement(work_area(100, 50, 1920, 1080), 1.0, "Done");
    assert_eq!(
        placement,
        osd::Placement {
            position: PhysicalPosition::new(950, 1034),
            size: LogicalSize::new(220.0, 44.0),
        }
    );
}

#[test]
fn long_messages_stop_growing_before_they_leave_the_work_area() {
    let message = "x".repeat(400);
    let placement = osd::placement(work_area(100, 50, 1920, 1080), 1.0, &message);
    assert_eq!(placement.size, LogicalSize::new(720.0, 44.0));
    assert_eq!(placement.position.x, 700);
    assert_eq!(placement.position.y, 1034);
    assert!(placement.position.x >= 100);
    assert!(placement.position.x + placement.size.width as i32 <= 2020);
}

#[test]
fn the_card_keeps_its_size_and_only_the_position_follows_the_monitor_scale() {
    let placement = osd::placement(work_area(100, 50, 1920, 1080), 1.5, "Done");
    // 330 and 66 are this card's *physical* px on that display; the window keeps 220 x 44.
    assert_eq!(placement.size, LogicalSize::new(220.0, 44.0));
    assert_eq!(placement.position.x, 895);
    assert_eq!(placement.position.y, 986);
}

#[test]
fn one_notice_keeps_one_size_on_every_display_scale() {
    // The owner's desktop pairs a 100% display with a 150% one. A notice that crossed over
    // grew 1.5x because a physical size was scaled again by the DPI change; the logical size
    // is the invariant that survives that move.
    // "Corrected text copied." is 22 monospace characters: 100 + 22 * 7.4.
    let message = "Corrected text copied.";
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let placement = osd::placement(work_area(0, 0, 3840, 2160), scale, message);
        assert_eq!(placement.size.height, 44.0, "scale {scale}");
        assert!(
            (placement.size.width - 262.8).abs() < 0.01,
            "scale {scale} gave {}",
            placement.size.width
        );
    }
}

#[test]
fn negative_monitor_origins_are_preserved() {
    let placement = osd::placement(work_area(-1920, -100, 1920, 1040), 1.0, "Done");
    assert_eq!(placement.position.x, -1070);
    assert_eq!(placement.position.y, 844);
}

#[test]
fn a_work_area_smaller_than_the_card_still_gets_an_on_screen_origin() {
    let placement = osd::placement(work_area(0, 0, 200, 60), 1.0, "Done");
    assert_eq!(placement.position.x, 0);
    assert_eq!(placement.position.y, 0);
    assert!(placement.size.width <= 200.0);
    assert!(placement.size.height <= 60.0);
}

#[test]
fn a_newer_message_supersedes_an_older_dismissal_generation() {
    let sequence = Sequence::new();
    let first = sequence.next();
    let second = sequence.next();
    assert!(first < second);
    assert!(!sequence.is_current(first));
    assert!(sequence.is_current(second));
}

#[test]
fn only_loading_stays_visible_until_replaced() {
    assert!(!OsdKind::Loading.auto_dismisses());
    assert!(OsdKind::Success.auto_dismisses());
    assert!(OsdKind::Warning.auto_dismisses());
    assert!(OsdKind::Info.auto_dismisses());
}

#[test]
fn the_payload_carries_text_as_data_never_markup() {
    let payload = osd::payload(7, "a </script> & <b>message</b>", OsdKind::Warning);
    assert_eq!(payload["seq"], 7);
    assert_eq!(payload["kind"], "warning");
    assert_eq!(payload["message"], "a </script> & <b>message</b>");
    assert_eq!(payload.as_object().unwrap().len(), 3);
}

#[tokio::test]
async fn an_unpainted_status_yields_the_executor_and_times_out() {
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;
    let applied = AtomicU64::new(0);
    let changed = tokio::sync::Notify::new();
    let wait = osd::wait_for_applied(&applied, &changed, 1, Duration::from_millis(20));
    let (rendered, concurrent) = tokio::join!(wait, async { 7 });
    assert!(!rendered);
    assert_eq!(concurrent, 7);
}

#[tokio::test]
async fn acknowledgement_wakes_the_current_message_but_an_old_ack_cannot_complete_it() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;
    let applied = AtomicU64::new(1);
    let changed = tokio::sync::Notify::new();
    changed.notify_one();
    assert!(!osd::wait_for_applied(&applied, &changed, 2, Duration::from_millis(1)).await);
    let (rendered, ()) = tokio::join!(
        osd::wait_for_applied(&applied, &changed, 2, Duration::from_secs(1)),
        async {
            tokio::task::yield_now().await;
            applied.store(2, Ordering::SeqCst);
            changed.notify_one();
        }
    );
    assert!(rendered);
    assert!(osd::wait_for_applied(&applied, &changed, 2, Duration::ZERO).await);
}

#[tokio::test]
async fn an_old_waiter_cannot_consume_a_new_messages_acknowledgement() {
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;
    let applied = AtomicU64::new(0);
    let changed = tokio::sync::Notify::new();
    let (old, current, ()) = tokio::join!(
        osd::wait_for_applied(&applied, &changed, 1, Duration::from_millis(20)),
        osd::wait_for_applied(&applied, &changed, 2, Duration::from_millis(20)),
        async {
            tokio::task::yield_now().await;
            osd::record_applied(&applied, &changed, 2);
        }
    );
    assert!(old && current);
}
