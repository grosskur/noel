//! External tree-sitter scanners use libc's wide character classes.
//! In the default C locale, iswalnum rejects even é in an HTML tag
//! or a Ruby heredoc identifier. Use UTF-8 only while parsing.

use std::ptr;

struct Locale(libc::locale_t);

impl Locale {
    fn utf8() -> Option<Self> {
        for name in [c"C.UTF-8", c"en_US.UTF-8", c"UTF-8"] {
            // SAFETY: name is terminated. A null base creates an owned
            // locale, never changing the process locale.
            let loc =
                unsafe { libc::newlocale(libc::LC_CTYPE_MASK, name.as_ptr(), ptr::null_mut()) };
            if !loc.is_null() {
                return Some(Self(loc));
            }
        }
        None
    }
}

impl Drop for Locale {
    fn drop(&mut self) {
        // SAFETY: the owning thread has finished every scoped use.
        unsafe {
            libc::freelocale(self.0);
        }
    }
}

pub(crate) fn with_utf8<T>(parse: impl FnOnce() -> T) -> T {
    thread_local! {
        static UTF8: Option<Locale> = Locale::utf8();
    }

    struct Restore(libc::locale_t);

    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: the previous thread locale stays valid for this
            // scope. A null return indicated failure to switch.
            if !self.0.is_null() {
                unsafe {
                    libc::uselocale(self.0);
                }
            }
        }
    }

    UTF8.with(|locale| {
        // SAFETY: the thread owns this locale and the guard restores
        // the previous one before returning or unwinding.
        let _restore = locale
            .as_ref()
            .map(|loc| Restore(unsafe { libc::uselocale(loc.0) }));
        parse()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parsing_restores_the_callers_locale() {
        // SAFETY: a null argument queries the current thread's locale.
        let current = || unsafe { libc::uselocale(std::ptr::null_mut()) };
        let before = current();
        super::with_utf8(|| {
            let outer = current();
            super::with_utf8(|| assert_eq!(current(), outer));
            assert_eq!(current(), outer);
        });
        assert_eq!(current(), before);
    }
}
