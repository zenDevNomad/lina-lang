# Native runtime notices

`cargo-about` covers the dependencies in Cargo's graph. For native CLI and
language server archives, `packaging/native.py --notices TARGET DIR` also
copies the standard library's `COPYRIGHT-library.html` and LLVM exception
from the selected Rust toolchain. The root `LICENSE` contains Apache 2.0.

- Linux musl builds use the [musl 1.2.5 release](https://musl.libc.org/releases/musl-1.2.5.tar.gz).
  `MUSL-COPYRIGHT.txt` is the archive's `COPYRIGHT`. The archive SHA-256 is
  `a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4`.
  Check [Rust's musl build script](https://github.com/rust-lang/rust/blob/1.99.0/src/ci/docker/scripts/musl.sh)
  when changing the pinned Rust version.
- Windows GNU builds include the [MinGW-w64 runtime notices](https://github.com/mingw-w64/mingw-w64/blob/v14.0.0/COPYING.MinGW-w64-runtime/COPYING.MinGW-w64-runtime.txt)
  with trailing spaces removed. Version 14 includes the notices from versions
  11 and 12 and adds the license for functions derived from musl. The GPL and
  GCC Runtime Library Exception texts come from the Rust toolchain's
  `share/doc/rust/licenses` directory. Windows MSVC builds use a different
  toolchain.

Review the upstream notices whenever the native toolchains change.
