//! Check the benchmark inputs without measuring wall time.

use noel_core::testing::Harness;

#[test]
fn tsx_latency_fixture_preserves_every_closing_paren() {
    // Batch indent-tsx-chain-closer covers the electric indentation. Only the
    // headless harness can check our background parser between edits.
    let sample = include_str!("../benches/latency/TaskList.tsx");
    let copies = 100_000 / sample.len() + 1;
    let source = sample.repeat(copies);
    let mut h = Harness::with_size(100, 30).file("bench.tsx", &source);
    h.ed.redisplay();
    // The benchmark samples 120 positions, which can miss individual
    // calls in the repeated source. Exercise each distinct site here.
    for (i, (offset, _)) in sample.match_indices(')').enumerate() {
        let pos = (i % copies) * sample.len() + offset + 1;
        h.ed.set_point(pos);
        h.type_keys("DEL");
        h.type_keys(")");
        assert_eq!(h.point(), pos, "sample byte {offset}");
        assert_eq!(h.ed.text_len(), source.len(), "sample byte {offset}");
    }
    assert!(h.text() == source);
}
