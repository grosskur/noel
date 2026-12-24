//! Dired's portable workflows live in tests/oracle/cases/dired-*.case.
//! Neither oracle can compare inode identity, mode bits, column widths,
//! directory times/free space or changes made by another process mid-command.
//! The batch file fixtures also cannot create symbolic links or raw byte names.
use noel_core::buffer::Mode;
use noel_core::testing::Harness;
use std::ffi::OsString;
use std::fs;
use std::os::unix::{
    ffi::OsStringExt,
    fs::{MetadataExt, PermissionsExt, symlink},
};
use std::path::Path;

fn dir() -> Harness {
    Harness::new()
        .file("docs/a.txt", "alpha\n")
        .file("docs/b b.txt", "beta\n")
        .file("docs/child/x", "x\n")
}

fn at(h: &Harness, s: &str) {
    assert!(
        h.text()[h.point()..].starts_with(s),
        "expected {s}, point {} in {} ({:?})",
        h.point(),
        h.text(),
        h.message()
    );
}

#[test]
fn startup_and_display() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "startup_and_display");
    let mut h = dir().resize(200, 24);
    let path = h.dir.path().join("docs");
    h.ed.visit_startup_file(&path, None).unwrap();
    assert_eq!(h.ed.cur().mode, Mode::Dired);
    assert_eq!(h.ed.cur().default_directory, path);
    assert!(h.ed.cur().is_read_only());
    assert!(!h.ed.cur().is_modified());
    at(&h, "a.txt");
    h.type_keys("( m");
    at(&h, "b b.txt");
    // The directory, free space and user/group columns vary per machine.
    // Compare the stable rows of the pinned terminal's compact listing.
    let screen = h.screen();
    assert!(
        screen
            .lines()
            .next()
            .unwrap()
            .starts_with(&format!("  {}:", path.display())),
        "{screen}"
    );
    let entries: Vec<_> = screen.lines().skip(1).take(5).map(str::trim_end).collect();
    assert_eq!(entries, ["  .", "  ..", "* a.txt", "  b b.txt", "  child"]);
    let (header, faces) = &h.ed.cur().props[0];
    assert_eq!(faces.as_slice(), &["dired-header"]);
    assert_eq!(&h.text()[header.clone()], path.to_string_lossy());
    assert!(screen.contains("docs                All L5"), "{screen}");
    assert!(h.text().contains("-rw"));
    assert!(h.ed.cur().is_modified());
    h.type_keys("U C-x C-q");
    assert!(h.ed.cur().is_read_only());
    h.type_keys("?");
    assert!(h.message().unwrap().contains("RET"));
    h.type_keys("C-u s C-a C-k -lSr RET");
    assert_eq!(h.ed.cur().mode_name(), "Dired by size");
    assert!(!h.text().lines().any(|l| l.ends_with(" ..")));
    at(&h, "b b.txt");
}

#[test]
fn navigation_is_bounded_and_preserves_the_other_windows_point() {
    let mut h = dir().keys("C-x C-j C-x 2 n m g");
    at(&h, "child");
    h.type_keys("C-x o");
    at(&h, "a.txt");
    h.type_keys("M-9 p M-9 n");
    assert_eq!(h.point(), h.text().len());
    h.type_keys("p");
    at(&h, "child");
    h.type_keys("M-2 DEL");
    at(&h, "a.txt");
    assert!(!h.text().contains("* "));
}

#[test]
fn alternate_requires_the_disabled_command_answer() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start(
        "workflow",
        "alternate_requires_the_disabled_command_answer",
    );
    // The oracle harness enables disabled commands for its editing cases.
    let mut h = dir().keys("C-x C-j n a n");
    assert_eq!(h.ed.cur().mode, Mode::Dired);
    h.type_keys("a SPC");
    assert_eq!(h.ed.cur().name, "b b.txt");
    assert!(h.ed.find_buffer("docs").is_none());
}

#[test]
fn executable_symlink_backup_and_autosave() {
    let mut h = dir();
    let base = h.dir.path().join("docs");
    fs::write(base.join("a.txt~"), "backup").unwrap();
    fs::write(base.join("#a.txt#"), "autosave").unwrap();
    symlink("a.txt", base.join("link")).unwrap();
    h.type_keys("C-x C-j M 755 RET * * w");
    assert_eq!(h.message().as_deref(), Some("a.txt"));
    h.type_keys("U * @ w");
    assert_eq!(h.message().as_deref(), Some("link"));
    h.type_keys("D yes RET");
    assert!(base.join("link").symlink_metadata().is_err());
    assert_eq!(fs::read_to_string(base.join("a.txt")).unwrap(), "alpha\n");
    assert_eq!(
        fs::metadata(base.join("a.txt"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    h.type_keys("~ # x yes RET");
    assert!(!base.join("a.txt~").exists());
    assert!(!base.join("#a.txt#").exists());
}

#[test]
fn link_targets_and_permissions() {
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "link_targets_and_permissions");
    let mut h = dir().keys("C-x C-j H hard RET");
    let base = h.dir.path().join("docs");
    assert_eq!(
        fs::metadata(base.join("hard")).unwrap().ino(),
        fs::metadata(base.join("a.txt")).unwrap().ino()
    );
    h.type_keys("j a.txt RET S absolute RET j a.txt RET Y child/relative RET");
    assert_eq!(
        fs::read_link(base.join("absolute")).unwrap(),
        base.join("a.txt")
    );
    assert_eq!(
        fs::read_link(base.join("child/relative")).unwrap(),
        Path::new("../a.txt")
    );
    h.type_keys("j absolute RET M 600 RET");
    assert!(h.message().unwrap().contains("symbolic link"));
    h.type_keys("j child RET Y child/here RET");
    assert_eq!(
        fs::read_link(base.join("child/here")).unwrap(),
        Path::new(".")
    );
}

#[test]
fn copy_preserves_binary_data_and_executable_permissions() {
    // The oracle serializes visited files as text and has no mode bits.
    let mut h = dir();
    let base = h.dir.path().join("docs");
    let bytes = vec![0xff; 2 * 1024 * 1024 + 11];
    fs::write(base.join("program"), &bytes).unwrap();
    fs::set_permissions(base.join("program"), fs::Permissions::from_mode(0o751)).unwrap();
    h.type_keys("C-x C-j j program RET C duplicate RET");
    let dest = base.join("duplicate");
    assert_eq!(fs::metadata(&dest).unwrap().mode() & 0o777, 0o751);
    assert!(fs::read(dest).unwrap() == bytes);
}

#[test]
fn stale_flag_and_renamed_replacement() {
    let mut h = dir().keys("C-x C-j d");
    let base = h.dir.path().join("docs");
    fs::rename(base.join("a.txt"), base.join("old")).unwrap();
    fs::write(base.join("a.txt"), "replacement").unwrap();
    h.type_keys("x yes RET");
    assert!(h.message().unwrap().contains("changed"));
    assert_eq!(
        fs::read_to_string(base.join("a.txt")).unwrap(),
        "replacement"
    );
    h.type_keys("g x");
    assert!(!h.text().lines().any(|l| l.starts_with('D')));
    assert!(base.join("old").exists());
}

#[test]
fn quoted_names_cannot_supply_fake_rows() {
    let mut h = dir();
    let base = h.dir.path().join("docs");
    // APFS refuses names that are not UTF-8 (EILSEQ), so only the
    // newline is tested on macOS.
    #[cfg(target_os = "macos")]
    let (name, quoted) = (&b"special\nD bad"[..], "special\\nD bad");
    #[cfg(not(target_os = "macos"))]
    let (name, quoted) = (&b"special\nD bad\xff"[..], "special\\nD bad\\377");
    let bad = OsString::from_vec(name.to_vec());
    fs::write(base.join(&bad), "strange").unwrap();
    h.type_keys("C-x C-j M-> p");
    at(&h, quoted);
    assert_eq!(h.text().lines().count(), 7);
    h.type_keys("d x yes RET");
    assert!(!base.join(bad).exists());
    assert!(base.join("a.txt").exists());
}

#[test]
fn recursive_delete_requires_separate_consent_and_never_follows_links() {
    let mut h = dir();
    let base = h.dir.path().join("docs");
    symlink("..", base.join("child/loop")).unwrap();
    h.type_keys("C-x C-j j child RET D yes RET no RET");
    assert!(base.join("child/x").exists());
    h.type_keys("C child/sub RET");
    assert!(!base.join("child/sub").exists());
    h.type_keys("C tree RET");
    assert_eq!(
        fs::read_link(base.join("tree/loop")).unwrap(),
        Path::new("..")
    );
    h.type_keys("D yes RET yes RET");
    assert!(!base.join("tree").exists());
    assert!(base.join("child/x").exists());
    assert!(base.join("a.txt").exists());
}

#[test]
fn canceled_copy_overwrite_and_parent_safety() {
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start(
        "workflow",
        "canceled_copy_overwrite_and_parent_safety",
    );
    let mut h = dir().keys("C-x C-j C b SPC b.txt RET n");
    let base = h.dir.path().join("docs");
    assert_eq!(fs::read_to_string(base.join("b b.txt")).unwrap(), "beta\n");
    let log = h.ed.find_buffer("*Dired log*").unwrap();
    let entry = h.ed.buf(log).contents();
    assert!(entry.contains("Copy: 1 of 1 file failed"));
    assert!(entry.contains("b b.txt"));
    h.type_keys("R C-g D C-g");
    assert_eq!(fs::read_to_string(base.join("a.txt")).unwrap(), "alpha\n");
    h.type_keys("p D");
    assert!(h.message().unwrap().contains(".."));
    h.type_keys("p R");
    assert!(h.message().unwrap().contains(".."));
    h.type_keys("n n C b SPC b.txt RET y");
    assert_eq!(fs::read_to_string(base.join("b b.txt")).unwrap(), "alpha\n");
}

#[test]
fn moved_visited_file_and_recovery_follow_unsaved_edits() {
    let mut h = dir().keys("C-e !");
    let b = h.ed.current;
    noel_core::files::auto_save_buffer(&mut h.ed, b).unwrap();
    let before = h.ed.buf(b).auto_save.file.clone().unwrap();
    h.type_keys("C-x C-j R changed.txt RET q");
    assert_eq!(h.ed.current, b);
    assert!(h.ed.cur().is_modified());
    assert_eq!(h.text(), "alpha!\n");
    assert!(!before.exists());
    let after = h.ed.buf(b).auto_save.file.clone().unwrap();
    assert_eq!(fs::read_to_string(after).unwrap(), "alpha!\n");
    h.type_keys("C-x C-s");
    assert_eq!(
        fs::read_to_string(h.dir.path().join("docs/changed.txt")).unwrap(),
        "alpha!\n"
    );
    assert!(!h.dir.path().join("docs/a.txt").exists());
}

#[test]
fn nested_listing_and_visited_file_follow_directory_rename() {
    let mut h = dir().keys("C-x C-f child/x RET C-x C-j ^ R new RET");
    let b = h.ed.find_buffer("x").unwrap();
    let new = h.dir.path().join("docs/new");
    assert_eq!(h.ed.buf(b).file.as_ref().unwrap().path, new.join("x"));
    assert!(!h.ed.buf(b).is_modified());
    h.type_keys("RET");
    assert_eq!(h.ed.cur().default_directory, new);
    at(&h, "x");
}

#[test]
fn random_keys_cannot_leave_the_fixture_by_parent_or_link() {
    let mut h = dir();
    h.ed.dired_root = Some(h.dir.path().canonicalize().unwrap());
    symlink("../..", h.dir.path().join("docs/outside")).unwrap();
    h.type_keys("C-x C-j j outside RET RET");
    assert_eq!(h.ed.cur().name, "docs");
    h.type_keys("^ ^");
    assert_eq!(h.ed.cur().default_directory, h.dir.path());
}

#[test]
fn dired_find_regexp() {
    // GNU's noninteractive regexp reader consumes stdin for this Dired
    // command. Batch key replay answers its prompt with EOF, and the
    // terminal listing includes the temporary directory's absolute path.
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "dired_find_regexp");
    let h = dir().keys("C-x C-j m n m A x RET");
    assert_eq!(
        h.ed.cur().mode,
        Mode::Xref,
        "{} {:?}",
        h.text(),
        h.message()
    );
    assert!(h.text().contains("child/x"));
    assert!(!h.text().contains("b b.txt"));
}

#[test]
fn replacement_rejects_stale_results() {
    // The batch oracle cannot replace a file on disk between questions.
    let mut h = Harness::new()
        .file("docs/a.txt", "red\n")
        .file("docs/b.txt", "red\n")
        .keys("C-x C-j m m Q red RET green RET .");
    let b = h.ed.find_buffer("b.txt").unwrap();
    let path = h.dir.path().join("docs/b.txt");
    fs::write(&path, "updated red\n").unwrap();
    h.type_keys("M-x fileloop-continue RET");
    assert!(h.message().unwrap().contains("Search results changed"));
    assert_eq!(h.ed.buf(b).contents(), "red\n");
    assert!(!h.ed.buf(b).is_modified());
    assert_eq!(fs::read_to_string(path).unwrap(), "updated red\n");
}

#[test]
fn view_preserves_a_previously_modified_buffer() {
    // Batch records only the selected buffer's text and modified flag.
    let mut h = dir().keys("C-e ! C-x C-j v");
    assert_eq!(h.text(), "alpha!\n");
    assert!(h.ed.cur().is_read_only());
    let b = h.ed.current;
    h.type_keys("q");
    assert_eq!(h.ed.cur().mode, Mode::Dired);
    assert!(!h.ed.buf(b).is_read_only());
    assert!(h.ed.buf(b).is_modified());
    h.type_keys("RET C-/");
    assert_eq!(h.text(), "alpha\n");
}

#[test]
fn marked_size_and_search_cancel() {
    // Batch Dired search reads stdin. A standalone Dired recording
    // would also include machine-specific file metadata.
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "marked_size_and_search_cancel");
    let mut h = dir().keys("C-x C-j * N");
    assert_eq!(h.message().as_deref(), Some("No marked files"));
    h.type_keys("m d * N");
    assert_eq!(
        h.message().as_deref(),
        Some("1 marked file (6 B total size)")
    );
    h.type_keys("A alpha C-g");
    assert_eq!(h.ed.cur().mode, Mode::Dired);
    assert!(h.ed.find_buffer("*xref*").is_none());
    at(&h, "child");
    h.type_keys("M-3 M-}");
    assert_eq!(h.message().as_deref(), Some("No next marked file"));
    at(&h, "child");
    h.type_keys("w");
    assert_eq!(h.message().as_deref(), Some("a.txt"));
    h.type_keys("A alpha RET");
    assert_eq!(h.ed.cur().mode, Mode::Xref);
    assert!(h.text().contains("a.txt"));
    assert!(!h.text().contains("b b.txt"));
}

#[test]
fn verbose_directory_listing() {
    // The listing includes local permissions, dates and ownership.
    #[cfg(debug_assertions)]
    let _trace = noel_core::testing::CommandTrace::start("workflow", "verbose_directory_listing");
    let mut h = dir();
    let file = h.ed.current;
    h.type_keys("C-u C-x C-d RET");
    assert_eq!(h.ed.current, file);
    let listing = h.ed.find_buffer("*Directory*").unwrap();
    assert_eq!(h.ed.windows_showing(listing).len(), 1);
    let buf = h.ed.buf(listing);
    assert!(buf.is_read_only());
    let text = buf.contents();
    assert!(
        text.lines()
            .any(|l| l.contains("-rw") && l.ends_with("a.txt"))
    );
    assert!(
        text.lines()
            .any(|l| l.contains("dr") && l.ends_with("child"))
    );
}

#[test]
fn redisplay_only_marked_entries() {
    // A separate writer changes the directory between two Dired commands.
    #[cfg(debug_assertions)]
    let _trace =
        noel_core::testing::CommandTrace::start("workflow", "redisplay_only_marked_entries");
    let mut h = dir().keys("C-x C-j m");
    let base = h.dir.path().join("docs");
    for name in ["a.txt", "b b.txt"] {
        fs::set_permissions(base.join(name), fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(base.join("new"), "new").unwrap();
    h.type_keys("l");
    let text = h.text();
    assert!(
        text.lines()
            .any(|l| l.starts_with("* -rwx") && l.ends_with("a.txt"))
    );
    assert!(
        !text
            .lines()
            .any(|l| l.contains("-rwx") && l.ends_with("b b.txt"))
    );
    assert!(!text.lines().any(|l| l.ends_with(" new")));
    at(&h, "b b.txt");
    h.type_keys("C-u l");
    assert!(
        h.text()
            .lines()
            .any(|l| l.contains("-rwx") && l.ends_with("b b.txt"))
    );
    h.type_keys("g");
    assert!(h.text().lines().any(|l| l.ends_with(" new")));
}
