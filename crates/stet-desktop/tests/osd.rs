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
            position: PhysicalPosition::new(962, 1024),
            size: LogicalSize::new(196.0, 54.0),
        }
    );
}

#[test]
fn long_messages_stop_growing_before_they_leave_the_work_area() {
    let message = "x".repeat(400);
    let placement = osd::placement(work_area(100, 50, 1920, 1080), 1.0, &message);
    assert_eq!(placement.size, LogicalSize::new(720.0, 54.0));
    assert_eq!(placement.position.x, 700);
    assert_eq!(placement.position.y, 1024);
    assert!(placement.position.x >= 100);
    assert!(placement.position.x + placement.size.width as i32 <= 2020);
}

#[test]
fn the_card_keeps_its_size_and_only_the_position_follows_the_monitor_scale() {
    let placement = osd::placement(work_area(100, 50, 1920, 1080), 1.5, "Done");
    // 294 and 81 are this card's *physical* px on that display; the window keeps 196 x 54.
    assert_eq!(placement.size, LogicalSize::new(196.0, 54.0));
    assert_eq!(placement.position.x, 913);
    assert_eq!(placement.position.y, 971);
}

#[test]
fn one_notice_keeps_one_size_on_every_display_scale() {
    // The owner's desktop pairs a 100% display with a 150% one. A notice that crossed over
    // grew 1.5x because a physical size was scaled again by the DPI change; the logical size
    // is the invariant that survives that move.
    // Conservative per-glyph advances for "Corrected text copied." give 162 + 136.7.
    let message = "Corrected text copied.";
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let placement = osd::placement(work_area(0, 0, 3840, 2160), scale, message);
        assert_eq!(placement.size.height, 54.0, "scale {scale}");
        assert!(
            (placement.size.width - 298.7).abs() < 0.01,
            "scale {scale} gave {}",
            placement.size.width
        );
    }
    assert!(
        osd::estimated_width(message) > 263.14 + 20.0,
        "the frameless window must have room for the measured 263.14 px card plus its gutter"
    );
}

#[test]
fn negative_monitor_origins_are_preserved() {
    let placement = osd::placement(work_area(-1920, -100, 1920, 1040), 1.0, "Done");
    assert_eq!(placement.position.x, -1058);
    assert_eq!(placement.position.y, 834);
}

#[test]
fn a_work_area_smaller_than_the_card_still_gets_an_on_screen_origin() {
    let placement = osd::placement(work_area(0, 0, 170, 50), 1.0, "Done");
    assert_eq!(placement.position.x, 0);
    assert_eq!(placement.position.y, 0);
    assert!(placement.size.width <= 170.0);
    assert!(placement.size.height <= 50.0);
}

#[test]
fn the_work_area_clamps_the_card_in_logical_units_on_a_scaled_display() {
    // 300 x 81 physical at 150% is 200 x 54 logical: the card is clamped by what the display
    // can show, not by the physical pixels the other direction would have compared against.
    let placement = osd::placement(work_area(0, 0, 300, 81), 1.5, &"x".repeat(400));
    assert_eq!(placement.size, LogicalSize::new(200.0, 54.0));
    assert_eq!(placement.position.x, 0);
    assert_eq!(placement.position.y, 0);
    // The card still occupies the whole work area at that factor: 300 x 81 physical.
    assert_eq!((placement.size.width * 1.5).round() as i32, 300);
}

#[test]
fn a_scale_factor_that_cannot_be_used_falls_back_to_one() {
    let reference = osd::placement(work_area(100, 50, 1920, 1080), 1.0, "Done");
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            osd::placement(work_area(100, 50, 1920, 1080), scale, "Done"),
            reference,
            "scale {scale}"
        );
    }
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
