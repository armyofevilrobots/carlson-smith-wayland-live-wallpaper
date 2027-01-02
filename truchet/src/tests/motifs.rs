use crate::motifs::{
    BLANK_MOTIF_INDEX, BLANK_MOTIF_NAME, CARLSON_MOTIF_NAMES, CARLSON_MOTIFS,
};
use crate::rng::{MotifPicker, Rng};

fn canonical(m: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut v: Vec<_> = m.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
    v.sort_unstable();
    v
}

fn rotate(m: &[(usize, usize)], turns: usize) -> Vec<(usize, usize)> {
    canonical(
        &m.iter()
            .map(|&(a, b)| ((a - 1 + 2 * turns) % 8 + 1, (b - 1 + 2 * turns) % 8 + 1))
            .collect::<Vec<_>>(),
    )
}

#[test]
fn names_match_motifs() {
    assert_eq!(CARLSON_MOTIF_NAMES.len(), CARLSON_MOTIFS.len());
}

#[test]
fn motif_picker_omits_excluded_tiles() {
    let excluded = (1u16 << 4) | (1u16 << 9); // "-" and "+"
    let mut rng = Rng::new(123);
    let mut picker = MotifPicker::new(excluded, 0);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..100 {
        seen.insert(picker.next(&mut rng, false));
    }
    assert!(!seen.contains(&4));
    assert!(!seen.contains(&9));
    assert_eq!(seen.len(), CARLSON_MOTIFS.len() - 2);

    // The inverse deck has its own exclusion mask.
    let mut picker = MotifPicker::new(1u16 << 9, (1u16 << 4) | (1u16 << 9));
    let mut regular = std::collections::HashSet::new();
    let mut inverse = std::collections::HashSet::new();
    for _ in 0..200 {
        regular.insert(picker.next(&mut rng, false));
        inverse.insert(picker.next(&mut rng, true));
    }
    assert!(!regular.contains(&9));
    assert!(regular.contains(&4), "regular '-' should still be allowed");
    assert!(!inverse.contains(&4));
    assert!(!inverse.contains(&9));
}

#[test]
fn motifs_are_the_fifteen_carlson_tiles_plus_blank() {
    assert_eq!(CARLSON_MOTIFS.len(), 16);
    assert_eq!(CARLSON_MOTIF_NAMES.len(), 16);
    assert_eq!(CARLSON_MOTIF_NAMES[BLANK_MOTIF_INDEX], BLANK_MOTIF_NAME);
    assert_eq!(BLANK_MOTIF_NAME, "0");
    assert!(CARLSON_MOTIFS[BLANK_MOTIF_INDEX].is_empty());

    // The fifteen Carlson motifs are closed under rotation.
    let carlson = &CARLSON_MOTIFS[..BLANK_MOTIF_INDEX];
    let set: Vec<_> = carlson.iter().map(|m| canonical(m)).collect();
    let mut seen = std::collections::HashSet::new();
    for m in carlson {
        for turns in 0..4 {
            assert!(
                set.contains(&rotate(m, turns)),
                "rotation of a Carlson motif left the 15-tile set"
            );
        }
        assert!(seen.insert(canonical(m)), "duplicate Carlson motif");
    }
    // The blank motif is its own rotation and has no connections.
    assert_eq!(canonical(CARLSON_MOTIFS[BLANK_MOTIF_INDEX]), Vec::new());
}
