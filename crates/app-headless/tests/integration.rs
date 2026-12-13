//! `lactose-app-headless`'s one test target (D150): each file beside this one is a module of
//! it, named after the file. Both run the binary in a subprocess.

#![forbid(unsafe_code)]

mod crash;
mod packs;
