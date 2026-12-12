//! Put adjacent menu controls in one instance range. Their labels follow
//! the range, but a popup and the incoming page must still cover the text
//! below them. Move sort keys before the frame copies any draw records.

use super::{band_of, record_index};
use crate::frame::MenuFace;
use kit_base::paint::MenuSurface;

pub(super) fn group(keys: &mut [u64], faces: &mut Vec<MenuFace>, batch: bool) {
    // Flat bands keep push order. Locate both ends before moving any keys.
    faces.retain_mut(|face| {
        let position = |pushed: u32| {
            keys.partition_point(|&key| {
                let band = band_of(key);
                (band as usize) < face.band as usize
                    || (band == face.band && record_index(key) < pushed as usize)
            }) as u32
        };
        face.paint = position(face.paint.start)..position(face.paint.end);
        !face.paint.is_empty()
    });
    faces.sort_unstable_by_key(|face| face.paint.start);
    if !batch {
        return;
    }
    let mut first = 0;
    for at in 1..faces.len() {
        let face = &faces[at];
        let previous = &faces[at - 1];
        if face.band != previous.band
            || face.opacity.to_bits() != previous.opacity.to_bits()
            || matches!(face.material, MenuSurface::Popup | MenuSurface::Panel)
            || faces[first..at]
                .iter()
                .any(|earlier| overlaps(earlier, face))
        {
            first = at;
            continue;
        }
        let start = previous.paint.end;
        let len = face.paint.end - face.paint.start;
        keys[start as usize..face.paint.end as usize].rotate_right(len as usize);
        faces[at].paint = start..start + len;
    }
}

fn overlaps(a: &MenuFace, b: &MenuFace) -> bool {
    let (a, b) = (a.rect, b.rect);
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Inspection can keep a subset of the painted records. Remap the sorted
/// intervals in a single walk because their push indices no longer ascend.
pub(super) fn filter(faces: &mut Vec<MenuFace>, kept: &[bool]) {
    let mut at = 0;
    let mut count = 0;
    let mut position = |end: u32| {
        while at < end as usize {
            count += u32::from(kept[at]);
            at += 1;
        }
        count
    };
    faces.retain_mut(|face| {
        face.paint = position(face.paint.start)..position(face.paint.end);
        !face.paint.is_empty()
    });
}
