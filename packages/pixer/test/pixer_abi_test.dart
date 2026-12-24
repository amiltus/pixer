@TestOn('vm')
library;

import 'package:pixer/pixer.dart';
import 'package:pixer/src/abi.dart';
import 'package:pixer/src/bindings/bindings.dart';
import 'package:test/test.dart';

void main() {
  test('the built library reports the expected version', () {
    expect(pixer_abi_version(), pixerAbiVersion);
  });

  test('a different version or a missing function is a StateError', () {
    expect(() => verifyAbi(() => pixerAbiVersion + 1), throwsStateError);
    expect(
      () => verifyAbi(() => throw ArgumentError('symbol not found')),
      throwsStateError,
    );
  });

  test('grayscale keeps transparency', () {
    final canvas = Pixer.canvas(4, 4, r: 200, g: 100, b: 50, a: 128);
    final gray = canvas.grayscale();
    addTearDown(canvas.dispose);
    addTearDown(gray.dispose);
    expect(gray.colorType, ColorType.luminanceAlpha);
  });
}
