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
        let Some(candidate) = project_one(point, region) else { continue };
        if candidate == point { return Some(point); }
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
    if region.size.w <= 0 || region.size.h <= 0 { return None; }
    let x = f64::from(region.loc.x);
    let y = f64::from(region.loc.y);
    Some((
        point.x.clamp(x, x + f64::from(region.size.w) - 1.0),
        point.y.clamp(y, y + f64::from(region.size.h) - 1.0),
    ).into())
}

/// Absolute devices are bound to a specific output, not the bounding box of
/// every monitor. The backend supplies coordinates transformed to that output's
/// logical size; convert to global space here before clamping.
pub(crate) fn absolute_pointer(
    local: Point<f64, Logical>,
    region: Rectangle<i32, Logical>,
) -> Option<Point<f64, Logical>> {
    project_pointer(
        (local.x + f64::from(region.loc.x), local.y + f64::from(region.loc.y)).into(),
        [region],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x:i32,y:i32,w:i32,h:i32)->Rectangle<i32,Logical>{
        Rectangle::new((x,y).into(),(w,h).into())
    }
    #[test]
    fn single_output_retains_previous_clamp_behavior(){
        let r=rect(0,0,100,80);
        assert_eq!(project_pointer((-5.0,999.0).into(),[r]),Some((0.0,79.0).into()));
        assert_eq!(project_pointer((12.5,14.0).into(),[r]),Some((12.5,14.0).into()));
    }
    #[test]
    fn adjacent_outputs_allow_crossing_and_negative_origins(){
        let regions=[rect(-1280,0,1280,720),rect(0,0,1920,1080)];
        assert_eq!(project_pointer((-400.5,300.0).into(),regions),Some((-400.5,300.0).into()));
        assert_eq!(project_pointer((10.0,300.0).into(),regions),Some((10.0,300.0).into()));
    }
    #[test]
    fn gaps_and_staggered_edges_project_to_real_output(){
        let regions=[rect(0,0,100,100),rect(140,40,100,100)];
        assert_eq!(project_pointer((115.0,50.0).into(),regions),Some((99.0,50.0).into()));
        assert_eq!(project_pointer((137.0,50.0).into(),regions),Some((140.0,50.0).into()));
        assert_eq!(project_pointer((170.0,0.0).into(),regions),Some((170.0,40.0).into()));
    }
    #[test]
    fn equal_distance_ties_follow_region_order(){
        let a=rect(0,0,11,11);let b=rect(20,0,11,11);
        assert_eq!(project_pointer((15.0,5.0).into(),[a,b]),Some((10.0,5.0).into()));
        assert_eq!(project_pointer((15.0,5.0).into(),[b,a]),Some((20.0,5.0).into()));
    }
    #[test]
    fn absolute_mapping_uses_selected_output_origin(){
        let r=rect(-1280,100,1280,720);
        assert_eq!(absolute_pointer((20.5,10.0).into(),r),Some((-1259.5,110.0).into()));
        assert_eq!(absolute_pointer((1280.0,720.0).into(),r),Some((-1.0,819.0).into()));
    }
    #[test]
    fn invalid_empty_or_removed_regions_are_safe(){
        assert_eq!(project_pointer((0.0,0.0).into(),[]),None);
        assert_eq!(project_pointer((0.0,0.0).into(),[rect(0,0,0,0)]),None);
        assert_eq!(project_pointer((f64::NAN,0.0).into(),[rect(0,0,100,100)]),None);
        assert_eq!(project_pointer((-100.0,50.0).into(),[rect(0,0,100,100)]),Some((0.0,50.0).into()));
    }
}
