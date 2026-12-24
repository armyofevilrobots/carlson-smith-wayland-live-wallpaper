use crate::motifs::{CARLSON_MOTIF_NAMES, CARLSON_MOTIFS};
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
    let mut picker = MotifPicker::new(excluded);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..100 {
        seen.insert(picker.next(&mut rng));
    }
    assert!(!seen.contains(&4));
    assert!(!seen.contains(&9));
    assert_eq!(seen.len(), CARLSON_MOTIFS.len() - 2);
}

#[test]
fn carlson_motifs_are_exactly_fifteen_and_closed_under_rotation() {
    assert_eq!(CARLSON_MOTIFS.len(), 15);
    let set: Vec<_> = CARLSON_MOTIFS.iter().map(|m| canonical(m)).collect();
    let mut seen = std::collections::HashSet::new();
    for m in CARLSON_MOTIFS {
        for turns in 0..4 {
            assert!(
                set.contains(&rotate(m, turns)),
                "rotation of a Carlson motif left the 15-tile set"
            );
        }
        assert!(seen.insert(canonical(m)), "duplicate Carlson motif");
    }
}
