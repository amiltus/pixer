`DejaVuSans.ttf` is the DejaVu Sans font (https://dejavu-fonts.github.io/),
used here only as a real TTF fixture for `ffi.rs`'s drawing-primitive unit
tests (font loading, text measurement, text drawing). It is not shipped in
any build output - production callers supply their own font bytes to
`pixer_font_load_from_memory`. Licensed under the Bitstream Vera License
plus the DejaVu changes (public domain-equivalent, redistribution and
embedding explicitly permitted): see
https://dejavu-fonts.github.io/License.html.
