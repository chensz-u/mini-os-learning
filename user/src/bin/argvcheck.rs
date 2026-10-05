#![no_std]
#![no_main]

use mini_user::*;

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    match argc {
        3 if unsafe { arg(0, argc, argv) } == Some("argvcheck")
            && unsafe { arg(1, argc, argv) } == Some("alpha")
            && unsafe { arg(2, argc, argv) } == Some("beta") =>
        {
            println!("USER shell argv argc=3 arg0=argvcheck arg1=alpha arg2=beta");
            0
        }
        5 if unsafe { arg(0, argc, argv) } == Some("argvcheck")
            && unsafe { arg(1, argc, argv) } == Some("a | b > c")
            && unsafe { arg(2, argc, argv) } == Some("")
            && unsafe { arg(3, argc, argv) } == Some("你好")
            && unsafe { arg(4, argc, argv) } == Some("x\\y") =>
        {
            println!("USER shell argv quoted=ok empty=utf8 operators=literal backslash=literal");
            0
        }
        _ => {
            println!("USER shell argv invalid argc={}", argc);
            99
        }
    }
}
