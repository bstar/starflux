# Android spatial layouts and private debug artwork, 2026-12-22

Before running the checker, SHA-256 matched the combined pin. Reversing
the seven changed entries and removing the added manifest reproduced the
previous checker byte for byte by digest, including the order of all 38
entries. Both old and new JSON encodings matched independently. All 31
other paths retained their hashes. No paths were removed.

| Path or digest | Original SHA-256 | Combined SHA-256 |
| --- | --- | --- |
| `android/artwork.sha256` | `added` | `f6d11877141b472285f48e67d83c61c099cb09679ac2502d454d11d6ef35382b` |
| `android/README.md` | `b6f03542d418ae5be30c0eee09bbf7e57735fce61fec860f1afdd07d3debdf03` | `64a993236cb31628350e267c104a850929538ab0cf00b4489591b29b9123b2ce` |
| `android/app/src/main/java/com/mysticaleve/fixture/Decks.kt` | `ffe67393130770a653e8f78a9b08d44ffc487fc22a411b260cfc4a1aa21b3554` | `9540473e31d1465508fcaae35b59dae9d26b9a6add20131322752e04164fd467` |
| `android/app/src/main/java/com/mysticaleve/fixture/Model.kt` | `dc09d176958f968e3ef3f11ac07fb9704e8824737ab661ef15298e1d3cec23cb` | `52b260e1e7607c5aade1c8c9bb31ed3a912d0621a07ebcbe6eaae13f2890895b` |
| `android/app/src/test/java/com/mysticaleve/fixture/ModelTest.kt` | `d68ef83a3211dafaa87b544f91a0853474065eca0c0d0fcfbd2e5daa0daae038` | `9d8bbd995c50b3f7c7fd1f06f83cf826c87a96fb2b544d90a6372d518626b097` |
| `android/app/src/androidTest/java/com/mysticaleve/fixture/GuestTest.kt` | `ff35e595ad42cfcaa321ec30ada3eda8f83f52b3f082c57972383e07e257359a` | `260064204002b5eda007568e5c6e5d2c6874c9e7ab5844e719b448ae77690d2b` |
| `workspace/ANDROID.md` | `703147325c77f137ae6ff2f45020d00bbda7e36dd7d0bffcf182892131ceb8a9` | `1aaf6c81d14a27d0dbf61cb520feabc2325192daf6bf86b75aea9a692da36de9` |
| `workspace/android-transaction.py` | `7a5c43a2dfa21fe81d85252cedf46450c723bb13af30ad5cbfaf5f6637cfcef6` | `5d0ef008f9b958afe6a16b94ca8a92fdd1f9d1cc1751d0f820e0f76486eb382f` |
| `workspace/android-preview.py` | `ccc22370766fa629b8ad5b94e87a45dac69fc6f9f5d9b6d1900dc1fd0520a104` | `859e340605b2127a4b5810672d7edb12ff82ce98aef7be4b82e2e2a2d380758e` |
| `Compact sorted JSON` | `59df0deefcb566033c0362c26f00d4f5fed211e94c3583d0a5fcd3d56981f6b4` | `5d5ce4526ea416234e8e98695a11600824189ebe5e14420fb3a7c55f1091891e` |
| `Raw JSON with LF` | `d880565b1ae20df5456a86ae96ba366fe4905748a0391e1989d3ee2f1ad84d32` | `589aa3de27e1d9e027c58ac237666d46e293a16f64fff50fd610396e0c34dd8a` |

The same Git base and seven workspace overlays below now yield a 136-file
inventory of `de50ccbd12044c9c36af4846d0ee56b69d58108e3f62372b737c655d322a9795`.
FLUX preparation hashes to `95ecca98ef9bf144921584038e0e31c698e7d0f4f4471e5a1a8f16e0af206c46`
and remote preflight to `913df9aa0c68fd2cd876975d8a2a99b20b2b38dddd9b3d40e692fcc9cbe42e97`.
Rust binds the seven-file source manifest at
`0ff851cdbab5997ec6e7d1a272fa9eeae76817897bf73ea1e60101212c07e722`.

The [replay tests](../../scripts/test-prepare-preview.py) use disposable
detached worktrees. Both slots supplied all 210 faces and five backs
directly from Git. Every WebP matched its manifest and private debug
snapshot byte for byte. With previews withheld, both snapshots retained
the deck resource and contained zero WebPs. No images entered Android
source. A changed manifest blocks dispatch. The lifecycle replay uses
stand-ins for desktop peers, Nix dispatch, Gradle and devices. Visual
fallback, spatial layout and zoom remain unverified on device.

# Android Decks & runes verification, 2026-12-22

At EVE base `f0d3112d181fe340fdabda8848aa35559def9522`, the original
checker matched the handoff before execution. Isolated Python ran those
bytes with `--json` and `--list`. The previous 36-entry inventory matched
both [diagnostics digests](android-diagnostics-verification.md). Its paths
retained their relative order. Direct hashes of all 38 inputs and the
ordered list matched the new JSON. Exactly 27 entries were unchanged,
nine changed, two were added and none were removed. The checker stays
outside the overlay. Raw JSON includes the final LF.

| Path or digest | Previous SHA-256 | Current SHA-256 |
| --- | --- | --- |
| `android/README.md` | `610fe68ea60a5151ed7012e299925b829b6f86e905e28e2a4f32067d53a0d0e9` | `b6f03542d418ae5be30c0eee09bbf7e57735fce61fec860f1afdd07d3debdf03` |
| `android/app/src/main/java/com/mysticaleve/fixture/Decks.kt` | `added` | `ffe67393130770a653e8f78a9b08d44ffc487fc22a411b260cfc4a1aa21b3554` |
| `android/app/src/main/res/raw/free_decks.json` | `added` | `57e58fcce07df339e652d73961c11b159c5a6d20ea01537ee2edc89f1e05d4c3` |
| `android/check.nix` | `67bde8df6460905d6297cc55bd830222d9e0abd02641510277b838e16f93543e` | `016473bc72e450698d86d8ffe9653f1303bb707b3ca8f0f94c75c9fe9484032f` |
| `android/app/src/main/java/com/mysticaleve/fixture/GuestApp.kt` | `d55c6b09bcd81cc65f09968be9907ce8b0a7ef4cd1a755146696854f3463754e` | `c25f56a9f15d6869cdbafd3e8f22c0f095c88afb5648c01b9cc81bbbbe5ec74e` |
| `android/app/src/main/java/com/mysticaleve/fixture/Model.kt` | `b2e2695e018818832ad1f3ee08abadebb71c2c849c4b6b6f68722d4d5b69ed3b` | `dc09d176958f968e3ef3f11ac07fb9704e8824737ab661ef15298e1d3cec23cb` |
| `android/app/src/test/java/com/mysticaleve/fixture/ModelTest.kt` | `7e40e5a5c48a4a37ad7a7625930cdb2789e5d220a866d9cfd7204199ee4649a8` | `d68ef83a3211dafaa87b544f91a0853474065eca0c0d0fcfbd2e5daa0daae038` |
| `android/app/src/androidTest/java/com/mysticaleve/fixture/GuestTest.kt` | `497c883f2979bb0266246cb26b6b521dbb7caaaf9c76ff7b897f33cb035cdc07` | `ff35e595ad42cfcaa321ec30ada3eda8f83f52b3f082c57972383e07e257359a` |
| `workspace/ANDROID.md` | `873f289ee2ebaacc4b6edc166193de5921466c4d908bcbed8bd5bccf5ebc825e` | `703147325c77f137ae6ff2f45020d00bbda7e36dd7d0bffcf182892131ceb8a9` |
| `workspace/android-session.sh` | `f1be5dde9e8c4c6c73828ed2f22a6777836b67e14b3b17ffd166425d6b7c89c6` | `3663f01d2b9f3c490fb747fde22a839a480f410e7933f2e813bb0c77808c8f40` |
| `workspace/android-transaction.py` | `d0a933a4e07e60c284d9d1a53f33633e6c3510f3371e08048f9f0654ea0404b5` | `7a5c43a2dfa21fe81d85252cedf46450c723bb13af30ad5cbfaf5f6637cfcef6` |
| `workspace/android-preview.py` | `6d6302d29e2a89278dd6a371f145d0cdffc97f4038de053fa96c23a3bc6ab85b` | `ccc22370766fa629b8ad5b94e87a45dac69fc6f9f5d9b6d1900dc1fd0520a104` |
| `Compact sorted JSON` | `c79b0c611347321a40b5635e3bc7943335d39101bd8ba8642942dcc6cb1d9547` | `59df0deefcb566033c0362c26f00d4f5fed211e94c3583d0a5fcd3d56981f6b4` |
| `Raw JSON with LF` | `d6eabbe1985cdbb63c5a1db0faefa8e2821df4b05be96286cfd204eb7c39ebda` | `d880565b1ae20df5456a86ae96ba366fe4905748a0391e1989d3ee2f1ad84d32` |

The 343,847 bytes in Android’s raw resource matched
`ios/Packages/EveKit/Sources/FeatureAstrology/Resources/free-decks.json`
directly. Rebuilding the 136-entry workspace map from Git blobs and the
seven workspace overlays reproduced the previous digest and yielded
`1208e254855f45162e3747a14da0df74b2d71e91d9244f4e3947e5d6a1a57502`.
The Rust binding covers all seven source pins through manifest SHA-256
`852727aecd9d380f685fef9d843abcd073227246257f98d5479cff5e1f5c3b18`.

## Verification boundaries

Use the [source preflight and four suites](android-diagnostics-verification.md#reproduction)
with a disposable HOME. Both detached slots exercised preparation, retry,
Kotlin edits, reconnect and offline lifecycle controls. The Gradle stand-in
checks the resource hash and edited Kotlin in the actual private build
snapshots. Resource drift blocks preview. Shutdown remains available with
invalid app inputs and a missing display. Desktop peers, companion builds,
Nix dispatch, Gradle, installation and devices were simulated.

The daemon was inaccessible. Cached tools were resolved against the locked
nixpkgs source using the read-only local Nix store. Offline Cargo lacked
the locked starcore checkout. The isolated Rust test used the unchanged
binding function and test body with cached project dependencies.
