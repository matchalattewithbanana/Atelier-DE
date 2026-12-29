//! Coordinate policy for pointer routing across mapped logical output regions.
//! Smithay Space remains the source of truth for output identity, transform,
//! scale, mode and global origin; no duplicated monitor registry is needed.
use smithay::utils::{Logical, Point, Rectangle};

/// Project a finite global point onto the nearest valid output. The iterator
/// order breaks equal-distance ties. Empty/disabled regions are ignored.
/// Preserve subpixel precision and the existing last-logical-pixel convention.
pub(crate) fn project_pointer(
    point: Point<f64, Logical>,
    regions: impl IntoIterator<Item = Rectangle<i32, Logical>>,
) -> Option<Point<f64, Logical>> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }
    let mut nearest = None;
    let mut best = f64::INFINITY;
    for region in regions {
        let Some(candidate) = project_one(point, region) else {
            continue;
        };
        if candidate == point {
            return Some(point);
        }
        let distance = (candidate.x - point.x).hypot(candidate.y - point.y);
        if nearest.is_none() || distance < best {
            nearest = Some(candidate);
            best = distance;
        }
    }
    nearest
}

fn project_one(
    point: Point<f64, Logical>,
    region: Rectangle<i32, Logical>,
) -> Option<Point<f64, Logical>> {
    if region.size.w <= 0 || region.size.h <= 0 {
        return None;
    }
    let x = f64::from(region.loc.x);
    let y = f64::from(region.loc.y);
    Some(
        (
            point.x.clamp(x, x + f64::from(region.size.w) - 1.0),
            point.y.clamp(y, y + f64::from(region.size.h) - 1.0),
        )
            .into(),
    )
}

/// Absolute devices are bound to a specific output, not the bounding box of
/// every monitor. The backend supplies coordinates transformed to that output's
/// logical size; convert to global space here before clamping.
pub(crate) fn absolute_pointer(
    local: Point<f64, Logical>,
    region: Rectangle<i32, Logical>,
) -> Option<Point<f64, Logical>> {
    project_pointer(
        (
            local.x + f64::from(region.loc.x),
            local.y + f64::from(region.loc.y),
        )
            .into(),
        [region],
    )
}

/// Translate the layer-shell's output-local non-exclusive zone into global
/// logical space. Clip to the actual output, including empty reservations,
/// and use widened arithmetic so hostile margins cannot overflow the sum.
pub(crate) fn global_work_area(
    output: Rectangle<i32, Logical>,
    local: Rectangle<i32, Logical>,
) -> Rectangle<i32, Logical> {
    fn axis(origin: i32, extent: i32, start: i32, length: i32) -> (i32, i32) {
        let extent = i64::from(extent.max(0));
        let start = i64::from(start);
        let end = (start + i64::from(length.max(0))).clamp(0, extent);
        let start = start.clamp(0, extent);
        let position =
            (i64::from(origin) + start).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        (position, (end - start).max(0) as i32)
    }
    let (x, w) = axis(output.loc.x, output.size.w, local.loc.x, local.size.w);
    let (y, h) = axis(output.loc.y, output.size.h, local.loc.y, local.size.h);
    Rectangle::new((x, y).into(), (w, h).into())
}

/// Choose one callback owner for a surface tree that spans outputs.
/// Largest visible bounding-box area wins; ties use mapped output order.
/// No output is chosen for a completely offscreen tree. This is a geometry
/// policy, not a measurement of actual unoccluded scanout pixels.
pub(crate) fn primary_for_rect<O>(
    rect: Rectangle<i32, Logical>,
    outputs: impl IntoIterator<Item = (O, Rectangle<i32, Logical>)>,
) -> Option<O> {
    fn overlap(a: i32, aw: i32, b: i32, bw: i32) -> i64 {
        let start = i64::from(a).max(i64::from(b));
        let end = (i64::from(a) + i64::from(aw.max(0))).min(i64::from(b) + i64::from(bw.max(0)));
        (end - start).max(0)
    }
    let mut best = 0;
    let mut chosen = None;
    for (output, region) in outputs {
        let area = overlap(rect.loc.x, rect.size.w, region.loc.x, region.size.w)
            * overlap(rect.loc.y, rect.size.h, region.loc.y, region.size.h);
        if area > best {
            best = area;
            chosen = Some(output);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }
    #[test]
    fn callback_owner_is_largest_overlap_and_ties_are_stable() {
        let regions = [
            ("left", rect(-100, 0, 100, 100)),
            ("right", rect(0, 0, 100, 100)),
        ];
        assert_eq!(
            primary_for_rect(rect(-20, 10, 80, 50), regions),
            Some("right")
        );
        assert_eq!(
            primary_for_rect(rect(-60, 10, 80, 50), regions),
            Some("left")
        );
        assert_eq!(
            primary_for_rect(rect(-40, 10, 80, 50), regions),
            Some("left")
        );
        assert_eq!(primary_for_rect(rect(200, 10, 80, 50), regions), None);
        assert_eq!(primary_for_rect(rect(-20, 10, 0, 50), regions), None);
    }
    #[test]
    fn callback_owner_handles_large_coordinates_without_overflow() {
        let r = rect(i32::MAX - 10, 0, 100, 100);
        assert_eq!(primary_for_rect(r, [(1, r)]), Some(1));
        assert_eq!(
            primary_for_rect(r, [(1, rect(i32::MIN, 0, 100, 100))]),
            None
        );
    }
    #[test]
    fn smithay_space_geometry_uses_logical_size_and_global_origin() {
        use smithay::{output::Scale, reexports::wayland_server::Display, utils::Transform};
        let display = Display::<crate::state::Atelier>::new().unwrap();
        let mut state = crate::state::Atelier::new(&display.handle(), Default::default()).unwrap();
        state.resize(1920, 1080);
        state.output.change_current_state(
            None,
            Some(Transform::Normal),
            Some(Scale::Integer(2)),
            Some((-960, 100).into()),
        );
        state.space.map_output(&state.output, (-960, 100));
        let region = state.space.output_geometry(&state.output).unwrap();
        assert_eq!(region, rect(-960, 100, 960, 540));
        assert_eq!(
            global_work_area(region, rect(0, 24, 960, 516)),
            rect(-960, 124, 960, 516)
        );
    }
    #[test]
    fn shrinking_single_output_reprojects_pointer_immediately() {
        use smithay::reexports::wayland_server::Display;
        let display = Display::<crate::state::Atelier>::new().unwrap();
        let mut state = crate::state::Atelier::new(&display.handle(), Default::default()).unwrap();
        state.resize(800, 600);
        state.pointer_position = (750.5, 580.0).into();
        state.resize(640, 480);
        assert_eq!(state.pointer_position, (639.0, 479.0).into());
    }
    #[test]
    fn local_reservations_translate_to_global_logical_work_area() {
        let output = rect(-1280, 100, 1280, 720);
        assert_eq!(
            global_work_area(output, rect(0, 32, 1280, 688)),
            rect(-1280, 132, 1280, 688)
        );
        assert_eq!(
            global_work_area(output, rect(20, 0, 1260, 700)),
            rect(-1260, 100, 1260, 700)
        );
    }
    #[test]
    fn reserved_areas_clip_and_do_not_overflow() {
        let output = rect(-100, 20, 100, 80);
        assert_eq!(global_work_area(output, rect(-10, -5, 200, 200)), output);
        assert_eq!(
            global_work_area(output, rect(0, 80, 100, 10)),
            rect(-100, 100, 100, 0)
        );
        assert_eq!(
            global_work_area(output, rect(i32::MAX, 0, i32::MAX, 80)),
            rect(0, 20, 0, 80)
        );
    }
    #[test]
    fn single_output_retains_previous_clamp_behavior() {
        let r = rect(0, 0, 100, 80);
        assert_eq!(
            project_pointer((-5.0, 999.0).into(), [r]),
            Some((0.0, 79.0).into())
        );
        assert_eq!(
            project_pointer((12.5, 14.0).into(), [r]),
            Some((12.5, 14.0).into())
        );
    }
    #[test]
    fn adjacent_outputs_allow_crossing_and_negative_origins() {
        let regions = [rect(-1280, 0, 1280, 720), rect(0, 0, 1920, 1080)];
        assert_eq!(
            project_pointer((-400.5, 300.0).into(), regions),
            Some((-400.5, 300.0).into())
        );
        assert_eq!(
            project_pointer((10.0, 300.0).into(), regions),
            Some((10.0, 300.0).into())
        );
    }
    #[test]
    fn gaps_and_staggered_edges_project_to_real_output() {
        let regions = [rect(0, 0, 100, 100), rect(140, 40, 100, 100)];
        assert_eq!(
            project_pointer((115.0, 50.0).into(), regions),
            Some((99.0, 50.0).into())
        );
        assert_eq!(
            project_pointer((137.0, 50.0).into(), regions),
            Some((140.0, 50.0).into())
        );
        assert_eq!(
            project_pointer((170.0, 0.0).into(), regions),
            Some((170.0, 40.0).into())
        );
    }
    #[test]
    fn equal_distance_ties_follow_region_order() {
        let a = rect(0, 0, 11, 11);
        let b = rect(20, 0, 11, 11);
        assert_eq!(
            project_pointer((15.0, 5.0).into(), [a, b]),
            Some((10.0, 5.0).into())
        );
        assert_eq!(
            project_pointer((15.0, 5.0).into(), [b, a]),
            Some((20.0, 5.0).into())
        );
    }
    #[test]
    fn absolute_mapping_uses_selected_output_origin() {
        let r = rect(-1280, 100, 1280, 720);
        assert_eq!(
            absolute_pointer((20.5, 10.0).into(), r),
            Some((-1259.5, 110.0).into())
        );
        assert_eq!(
            absolute_pointer((1280.0, 720.0).into(), r),
            Some((-1.0, 819.0).into())
        );
    }
    #[test]
    fn invalid_empty_or_removed_regions_are_safe() {
        assert_eq!(project_pointer((0.0, 0.0).into(), []), None);
        assert_eq!(project_pointer((0.0, 0.0).into(), [rect(0, 0, 0, 0)]), None);
        assert_eq!(
            project_pointer((f64::NAN, 0.0).into(), [rect(0, 0, 100, 100)]),
            None
        );
        assert_eq!(
            project_pointer((-100.0, 50.0).into(), [rect(0, 0, 100, 100)]),
            Some((0.0, 50.0).into())
        );
    }
}
