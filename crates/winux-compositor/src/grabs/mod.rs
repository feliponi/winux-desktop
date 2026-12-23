//! Pointer grabs: what the pointer does while a window is being dragged.

mod move_grab;
mod resize_grab;

pub use resize_grab::resize_icon;

/// Implements the parts of `PointerGrab` that window drags pass through unchanged.
macro_rules! forward_other_events {
    () => {
        fn relative_motion(
            &mut self,
            data: &mut Winux,
            handle: &mut PointerInnerHandle<'_, Winux>,
            focus: Option<(WlSurface, Point<f64, Logical>)>,
            event: &RelativeMotionEvent,
        ) {
            handle.relative_motion(data, focus, event);
        }

        fn button(
            &mut self,
            data: &mut Winux,
            handle: &mut PointerInnerHandle<'_, Winux>,
            event: &ButtonEvent,
        ) {
            handle.button(data, event);
            if !handle.current_pressed().contains(&self.start_data.button) {
                handle.unset_grab(self, data, event.serial, event.time, true);
            }
        }

        fn axis(
            &mut self,
            data: &mut Winux,
            handle: &mut PointerInnerHandle<'_, Winux>,
            details: AxisFrame,
        ) {
            handle.axis(data, details);
        }

        fn frame(&mut self, data: &mut Winux, handle: &mut PointerInnerHandle<'_, Winux>) {
            handle.frame(data);
        }

        forward_other_events!(@gestures
            gesture_swipe_begin: GestureSwipeBeginEvent,
            gesture_swipe_update: GestureSwipeUpdateEvent,
            gesture_swipe_end: GestureSwipeEndEvent,
            gesture_pinch_begin: GesturePinchBeginEvent,
            gesture_pinch_update: GesturePinchUpdateEvent,
            gesture_pinch_end: GesturePinchEndEvent,
            gesture_hold_begin: GestureHoldBeginEvent,
            gesture_hold_end: GestureHoldEndEvent,
        );

        fn start_data(&self) -> &GrabStartData<Winux> {
            &self.start_data
        }
    };
    (@gestures $($method:ident: $event:ty,)*) => {
        $(fn $method(
            &mut self,
            data: &mut Winux,
            handle: &mut PointerInnerHandle<'_, Winux>,
            event: &$event,
        ) {
            handle.$method(data, event);
        })*
    };
}
use forward_other_events;
