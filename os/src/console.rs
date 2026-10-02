use core::fmt::{self, Write};
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            crate::sbi::putchar(b);
        }
        Ok(())
    }
}
pub fn print(args: fmt::Arguments) {
    Console.write_fmt(args).unwrap();
}
#[macro_export]
macro_rules! print { ($($a:tt)*) => { $crate::console::print(format_args!($($a)*)) }; }
#[macro_export]
macro_rules! println { () => { $crate::print!("\n") }; ($($a:tt)*) => {
    $crate::console::print(format_args!("{}\n", format_args!($($a)*))) }; }
