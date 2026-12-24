@TestOn('vm')
library;

import 'dart:io';

import 'package:code_assets/code_assets.dart';
import 'package:pixer/src/hook/download_asset.dart';
import 'package:pixer/src/hook/hashes.dart';
import 'package:pixer/src/hook/targets.dart';
import 'package:test/test.dart';

void main() {
  test('assets are hashed with SHA-256', () async {
    final directory = Directory.systemTemp.createTempSync('pixer_hash_');
    addTearDown(() => directory.deleteSync(recursive: true));
    final file = File('${directory.path}/abc')..writeAsStringSync('abc');
    expect(
      await hashAsset(file),
      'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
    );
  });

  test('every supported target has a SHA-256 hash', () {
    for (final (os, architecture, iOSSdk) in supportedTargets) {
      final name = os.dylibFileName(createTargetName(os, architecture, iOSSdk));
      expect(assetHashes[name], matches(r'^[0-9a-f]{64}$'), reason: name);
    }
  });
}
