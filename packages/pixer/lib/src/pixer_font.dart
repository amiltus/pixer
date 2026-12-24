import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'abi.dart';
import 'bindings/bindings.dart';
import 'pixer_exception.dart';

/// A loaded font, used with [Pixer.drawText] and [Pixer.measureTextWidth].
///
/// Call [dispose] when done with it. A finalizer provides a safety net but
/// is not guaranteed to run, so explicit disposal is the only reliable
/// strategy — the same contract as [Pixer] itself.
final class PixerFont implements ffi.Finalizable {
  PixerFont._(this._handle) : assert(_handle != ffi.nullptr) {
    _finalizer.attach(this, _handle.cast(), detach: this);
  }

  static final _finalizer = ffi.NativeFinalizer(
    ffi.Native.addressOf<
        ffi.NativeFunction<ffi.Void Function(ffi.Pointer<FontHandle>)>>(
      pixer_font_free,
    ).cast(),
  );

  final ffi.Pointer<FontHandle> _handle;
  bool _isDisposed = false;

  /// Whether the native resources have been disposed.
  bool get isDisposed => _isDisposed;

  ffi.Pointer<FontHandle> get handleForPixer {
    _checkDisposed();
    return _handle;
  }

  /// Loads a font from in-memory TrueType/OpenType font file bytes.
  ///
  /// Throws [DecodingException] if the bytes are empty or don't parse as a
  /// font.
  factory PixerFont.fromBytes(Uint8List bytes) {
    ensureNativeLibrary();
    if (bytes.isEmpty) {
      throw DecodingException('font bytes are empty');
    }
    final dataPtr = malloc.allocate<ffi.Uint8>(bytes.length);
    try {
      dataPtr.asTypedList(bytes.length).setAll(0, bytes);
      final handle = pixer_font_load_from_memory(dataPtr, bytes.length);
      if (handle == ffi.nullptr) {
        throw DecodingException('font bytes could not be parsed');
      }
      return PixerFont._(handle);
    } finally {
      malloc.free(dataPtr);
    }
  }

  void _checkDisposed() {
    if (_isDisposed) {
      throw InvalidPointerException('font has been disposed');
    }
  }

  /// Disposes the native resources.
  void dispose() {
    if (!_isDisposed) {
      _finalizer.detach(this);
      pixer_font_free(_handle);
      _isDisposed = true;
    }
  }
}
