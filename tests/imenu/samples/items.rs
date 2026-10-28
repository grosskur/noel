pub(crate) fn a() {}
pub(in crate::foo) fn b() {}
pub(self) struct C;
pub (super) enum D {}
pub(foo) fn bad_vis() {}
pub   fn spaced() {}
default fn dflt() {}
pub default unsafe fn dflt2() {}
const fn cfn() {}
pub const unsafe fn cufn() {}
async unsafe fn aufn() {}
unsafe extern "C" fn ext() {}
extern "C" fn ext2() {}
extern fn ext3() {}
extern "" fn ext4() {}
pub extern "system" fn ext5() {}
unsafe impl Send for X {}
impl<'a> Foo<'a> {}
impl< 'b > Bar {}
impl<T> Baz<T> {}
impl fmt::Display for Y {}
impl !Send for Z {}
trait T1 {}
pub unsafe trait T2 {}
type Alias = u8;
union U { a: u8 }
mod m;
mod n { fn inner() {} }
macro_rules! mac { () => {} }
macro_rules!mac2 { () => {} }
fn r#raw() {}
fn ünï() {}
fn _under() {}
fn x1() {} fn x2() {}
    fn indented() {}
	fn tabbed() {}
// fn commented() {}
/* fn block() {}
fn inblock() {} */
let s = "
fn instring() {}
";
let r = r#"
fn inraw() {}
"#;
struct Gen<T> {}
enum E<'a> {}
pub(crate)fn nospace() {}
asyncfn x() {}
const X: u8 = 1;
static Y: u8 = 1;
fn last()
