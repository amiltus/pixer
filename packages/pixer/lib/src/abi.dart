import 'bindings/bindings.dart';

/// Must match `ABI_VERSION` in the Rust library.
const pixerAbiVersion = 1;

/// Throws a [StateError] unless the loaded native library matches this package.
/// Checked once; call before any other native function.
void ensureNativeLibrary() => _checked;

final bool _checked = verifyAbi(pixer_abi_version);

/// [readVersion] fails with an [ArgumentError] when the library predates the
/// version function, or could not be loaded at all.
bool verifyAbi(int Function() readVersion) {
  const advice = 'Use a binary built for this version of pixer, '
      'or set the `local_build` user define to build it from source.';
  final int actual;
  try {
    actual = readVersion();
  } on ArgumentError catch (error) {
    throw StateError(
        'The pixer native library is missing or outdated. $advice\n$error');
  }
  if (actual != pixerAbiVersion) {
    throw StateError('The pixer native library has ABI version $actual, '
        'but $pixerAbiVersion is required. $advice');
  }
  return true;
}
