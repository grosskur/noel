//! Opt-in command counts for one test case. Scope the trace to the
//! test thread so nested editor loops and keyboard macros count too.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

type Counts = BTreeMap<&'static str, (usize, usize)>;

thread_local! {
    static COUNTS: RefCell<Option<Counts>> = const { RefCell::new(None) };
}

pub struct CommandTrace(PathBuf);

impl CommandTrace {
    /// The reporting recipe gives each run a fresh directory. A file per
    /// case keeps parallel tests separate, even across test binaries.
    pub fn start(suite: &str, case: &str) -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("NOEL_COMMAND_TRACE_DIR")?).join(suite);
        assert!(COUNTS.replace(Some(Counts::new())).is_none());
        Some(Self(dir.join(format!("{case}.json"))))
    }

    pub(crate) fn record(name: &'static str, ok: bool) {
        COUNTS.with_borrow_mut(|trace| {
            if let Some(counts) = trace {
                let (completed, errors) = counts.entry(name).or_default();
                if ok {
                    *completed += 1;
                } else {
                    *errors += 1;
                }
            }
        });
    }
}

impl Drop for CommandTrace {
    fn drop(&mut self) {
        let trace = COUNTS.take();
        if !std::thread::panicking() {
            std::fs::write(&self.0, serde_json::to_vec(&trace.unwrap()).unwrap())
                .unwrap_or_else(|e| panic!("writing {}: {e}", self.0.display()));
        }
    }
}
