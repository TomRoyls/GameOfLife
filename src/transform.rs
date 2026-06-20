//! Pure geometric transformations on relative-coordinate pattern vectors.
//!
//! Each function takes coordinates anchored at (0, 0) and returns the
//! transformed coordinates, also normalized back to (0, 0) so the result is
//! directly stampable. Composition is associative: `flip_h(rotate_cw(p))`
//! yields the same shape regardless of which transformation you consider
//! "first" in your head.

/// Rotate 90° clockwise around the pattern's centre, then re-anchor at (0, 0).
///
/// For a coordinate (x, y) in a grid of width W and height H, clockwise
/// rotation maps to (H - 1 - y, x). After rotation the new bounding box is
/// H x W (axes swap), and we shift by the new minimums to keep the result
/// anchored at the origin.
pub fn rotate_cw(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
    let out: Vec<(usize, usize)> = coords.iter().map(|&(x, y)| (max_y - y, x)).collect();
    normalize(&out)
}

/// Rotate 90° counter-clockwise.
pub fn rotate_ccw(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
    let out: Vec<(usize, usize)> = coords.iter().map(|&(x, y)| (y, max_x - x)).collect();
    normalize(&out)
}

/// Rotate 180°. Equivalent to `rotate_cw` applied twice.
pub fn rotate_180(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
    let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
    let out: Vec<(usize, usize)> = coords
        .iter()
        .map(|&(x, y)| (max_x - x, max_y - y))
        .collect();
    // 180° preserves the origin mathematically; we still call normalize to
    // be defensive against future changes to the rotation formula.
    normalize(&out)
}

pub fn flip_h(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
    let out: Vec<(usize, usize)> = coords.iter().map(|&(x, y)| (max_x - x, y)).collect();
    normalize(&out)
}

pub fn flip_v(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
    let out: Vec<(usize, usize)> = coords.iter().map(|&(x, y)| (x, max_y - y)).collect();
    normalize(&out)
}

fn normalize(coords: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if coords.is_empty() {
        return Vec::new();
    }
    let min_x = coords.iter().map(|&(x, _)| x).min().unwrap();
    let min_y = coords.iter().map(|&(_, y)| y).min().unwrap();
    coords
        .iter()
        .map(|&(x, y)| (x - min_x, y - min_y))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn set(coords: &[(usize, usize)]) -> HashSet<(usize, usize)> {
        coords.iter().copied().collect()
    }

    fn l_shape() -> Vec<(usize, usize)> {
        // L tetromino (lying on its long edge):
        //   O..
        //   O..
        //   OOO
        vec![(0, 0), (0, 1), (0, 2), (1, 2), (2, 2)]
    }

    #[test]
    fn rotate_cw_swaps_axes_and_reanchors() {
        let l = l_shape();
        let rotated = rotate_cw(&l);
        // After CW rotation the L should point rightward at the bottom:
        //   OOO
        //   O..
        //   O..
        let expected = vec![(0, 0), (1, 0), (2, 0), (0, 1), (0, 2)];
        assert_eq!(set(&rotated), set(&expected));
    }

    #[test]
    fn rotate_ccw_is_inverse_of_rotate_cw() {
        let original = l_shape();
        let restored = rotate_ccw(&rotate_cw(&original));
        assert_eq!(set(&restored), set(&original));
        let restored = rotate_cw(&rotate_ccw(&original));
        assert_eq!(set(&restored), set(&original));
    }

    #[test]
    fn rotate_180_equals_rotate_cw_twice() {
        let p = l_shape();
        let via_180 = rotate_180(&p);
        let via_cw2 = rotate_cw(&rotate_cw(&p));
        assert_eq!(set(&via_180), set(&via_cw2));
    }

    #[test]
    fn four_cw_rotations_return_to_original() {
        let original = l_shape();
        let mut p = original.clone();
        for _ in 0..4 {
            p = rotate_cw(&p);
        }
        assert_eq!(set(&p), set(&original));
    }

    #[test]
    fn flip_h_then_flip_h_is_identity() {
        let original = l_shape();
        let restored = flip_h(&flip_h(&original));
        assert_eq!(set(&restored), set(&original));
    }

    #[test]
    fn flip_v_then_flip_v_is_identity() {
        let original = l_shape();
        let restored = flip_v(&flip_v(&original));
        assert_eq!(set(&restored), set(&original));
    }

    #[test]
    fn flip_h_distinct_from_flip_v_for_asymmetric_shape() {
        let original = l_shape();
        let h = flip_h(&original);
        let v = flip_v(&original);
        assert_ne!(
            set(&h),
            set(&original),
            "h-flip should change an asymmetric shape"
        );
        assert_ne!(
            set(&v),
            set(&original),
            "v-flip should change an asymmetric shape"
        );
        assert_ne!(set(&h), set(&v), "h-flip and v-flip must differ for an L");
    }

    #[test]
    fn empty_input_yields_empty_output_for_all_transforms() {
        let empty: Vec<(usize, usize)> = Vec::new();
        assert!(rotate_cw(&empty).is_empty());
        assert!(rotate_ccw(&empty).is_empty());
        assert!(rotate_180(&empty).is_empty());
        assert!(flip_h(&empty).is_empty());
        assert!(flip_v(&empty).is_empty());
    }

    #[test]
    fn symmetric_block_is_invariant_under_all_transforms() {
        let block = vec![(0, 0), (1, 0), (0, 1), (1, 1)];
        for t in [
            rotate_cw(&block),
            rotate_ccw(&block),
            rotate_180(&block),
            flip_h(&block),
            flip_v(&block),
        ] {
            assert_eq!(set(&t), set(&block));
        }
    }

    #[test]
    fn transforms_preserve_population() {
        let original = l_shape();
        let n = original.len();
        assert_eq!(rotate_cw(&original).len(), n);
        assert_eq!(rotate_ccw(&original).len(), n);
        assert_eq!(rotate_180(&original).len(), n);
        assert_eq!(flip_h(&original).len(), n);
        assert_eq!(flip_v(&original).len(), n);
    }

    #[test]
    fn output_is_anchored_at_origin() {
        for transformed in [
            rotate_cw(&l_shape()),
            rotate_ccw(&l_shape()),
            rotate_180(&l_shape()),
            flip_h(&l_shape()),
            flip_v(&l_shape()),
        ] {
            let min_x = transformed.iter().map(|&(x, _)| x).min().unwrap();
            let min_y = transformed.iter().map(|&(_, y)| y).min().unwrap();
            assert_eq!(min_x, 0, "output not anchored at x=0: {transformed:?}");
            assert_eq!(min_y, 0, "output not anchored at y=0: {transformed:?}");
        }
    }
}
