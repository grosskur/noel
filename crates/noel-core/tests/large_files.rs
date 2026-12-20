//! The batch oracle cannot exercise noel's background parser.

use noel_core::testing::Harness;

#[test]
fn closing_an_import_block_in_a_large_go_file_keeps_column_zero() {
    let header = "package p\n\nimport (\n\t\"time\"\n)\n\n";
    let mut src = String::from(header);
    for i in 0..45_001 {
        src.push_str(&format!("func f{i}() time.Time {{ return time.Now() }}\n"));
    }
    let mut h = Harness::new().file("bench.go", &src);
    h.ed.redisplay();
    let after = header.find(')').unwrap() + 1;
    h.ed.set_point(after);
    h.type_keys("DEL");
    h.type_keys(")");
    assert_eq!(h.point(), after);
    assert!(h.text() == src);
}

#[test]
fn closing_a_go_initializer_call_while_parsing_keeps_the_tab() {
    let sample = include_str!("../../../tests/highlight/samples/cache.go");
    let source = sample.repeat(100_000 / sample.len() + 1);
    let mut h = Harness::new().file("cache.go", &source);
    h.ed.redisplay();
    let call = "expires: time.Now()";
    for (pos, _) in source.match_indices(call) {
        h.ed.set_point(pos + call.len());
        h.type_keys("DEL");
        h.type_keys(")");
        assert_eq!(h.point(), pos + call.len());
        assert_eq!(h.ed.text_len(), source.len());
    }
    assert_eq!(h.text(), source);
}

#[test]
fn closing_a_multiline_call_in_a_large_tsx_file_keeps_its_indent() {
    let sample = include_str!("../../../tests/highlight/samples/TaskList.tsx");
    let src = sample.repeat(2_000_000 / sample.len() + 1);
    let after = 12 * sample.len() + sample.find("\n  );").unwrap() + 4;
    let mut h = Harness::new().file("bench.tsx", &src);
    h.ed.redisplay();
    h.ed.set_point(after);
    h.type_keys("DEL");
    h.type_keys(")");
    assert_eq!(h.point(), after);
    assert!(h.text() == src);
}

#[test]
fn rapid_edits_before_a_closing_line_in_large_rust_preserve_indentation() {
    let item = "fn f() {\n    call(\n        value,\n    );\n}\n";
    let src = item.repeat((1 << 20) / item.len() + 1);
    let mut h = Harness::new().file("bench.rs", &src);
    h.ed.redisplay();
    let start = src.len() / item.len() / 2 * item.len();
    let arg = start + item.find("value").unwrap();
    let close = start + item.find(");").unwrap();
    for _ in 0..3 {
        h.ed.set_point(arg);
        h.type_keys("t m p DEL DEL DEL");
        h.ed.set_point(close + 1);
        h.type_keys("DEL");
        h.type_keys(")");
        assert_eq!(h.point(), close + 1);
    }
    assert!(h.text() == src);
}

#[test]
fn scala_unmatched_closers_do_not_block_the_next_key() {
    // Timeouts cannot be asserted by the Emacs oracle. Run in a child
    // so even a scanner that stops polling cannot hang the test suite.
    if std::env::var_os("NOEL_SCALA_BLINK_CHILD").is_some() {
        let mut h = Harness::with_size(40, 10).file("Main.scala", "x\n");
        h.type_keys("C-e C-u 94099 }");
        h.type_keys("z");
        assert_eq!(h.point(), 94101);
        assert!(h.text().ends_with("}z\n"));
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "scala_unmatched_closers_do_not_block_the_next_key",
        ])
        .env("NOEL_SCALA_BLINK_CHILD", "1")
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("matching a closing brace blocked input");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn retyping_an_inner_call_in_large_rust_keeps_its_block_indentation() {
    let sample = include_str!("../../../tests/highlight/samples/ring.rs");
    let source = sample.repeat(2_000_000 / sample.len() + 1);
    let mut h = Harness::new().file("bench.rs", &source);
    h.ed.redisplay();
    let call = "counts.entry(word.to_lowercase())";
    for copy in [1, 7, 11, 16] {
        let end = copy * sample.len() + sample.find(call).unwrap() + call.len();
        for pos in [end - 1, end] {
            h.ed.set_point(pos);
            h.type_keys("DEL");
            h.type_keys(")");
            assert_eq!(h.point(), pos);
            assert_eq!(h.ed.text_len(), source.len());
        }
    }
    assert!(h.text() == source);
}
