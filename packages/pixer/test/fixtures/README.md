`DejaVuSans.ttf` is the DejaVu Sans font (https://dejavu-fonts.github.io/),
used here only as a real TTF fixture for this package's drawing-primitive
tests (font loading, text measurement, text drawing). It is not shipped in
any build output - production callers supply their own font bytes to
`PixerFont.fromBytes`. Licensed under the Bitstream Vera License plus the
DejaVu/Arev changes (redistribution and embedding explicitly permitted,
with a few conditions - see `DejaVuSans-LICENSE.txt` in this directory for
the full text, or https://dejavu-fonts.github.io/License.html). A second
copy lives at
`native/test-assets/DejaVuSans.ttf` for the Rust-side unit tests in
`native/src/ffi.rs`, since that crate can't reach into this package's
`test/` directory from its own `#[cfg(test)]` code.
