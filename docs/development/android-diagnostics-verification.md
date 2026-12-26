# Android diagnostics verification, 2026-12-22

Reviewed EVE base `f0d3112d181fe340fdabda8848aa35559def9522` on x86_64-linux.
The original checker matched the handoff before execution. Its isolated
`--list` and `--json` agreed with the previous raw inventory in all 36
positions. Direct SHA-256 checks of all 36 source files matched the new map.
The first three rows below were the only overlay changes. The other 33
digests were identical. The checker is outside the overlay.

| Input | Previous SHA-256 | Reviewed SHA-256 |
| --- | --- | --- |
| `workspace/ANDROID.md` | `be8929bf2c48bd92b242827b57fc8b0e15f9ed88b2ea1e1c3bc02c883bbd199f` | `873f289ee2ebaacc4b6edc166193de5921466c4d908bcbed8bd5bccf5ebc825e` |
| `workspace/android-session.sh` | `649168ca24fdae215c5749853279e6eb36b7b40f91c880a8d1045eed2c2c7a3c` | `f1be5dde9e8c4c6c73828ed2f22a6777836b67e14b3b17ffd166425d6b7c89c6` |
| `workspace/android-transaction.py` | `aa704bcb17cfb40c22bc3a55609998e6c4ecbe1ec4dce2ac68360002d168f94b` | `d0a933a4e07e60c284d9d1a53f33633e6c3510f3371e08048f9f0654ea0404b5` |
| `workspace/android-preview.py` | `26dce5660c22c966f2d9b6856c296029b0d2d9bd7dc3a6715bedcb68e7604eee` | `6d6302d29e2a89278dd6a371f145d0cdffc97f4038de053fa96c23a3bc6ab85b` |
| `Compact sorted JSON` | `419195748c9e004596e97309e21cc6ba8bb74ba521ddd1e916f99672ea6c4902` | `c79b0c611347321a40b5635e3bc7943335d39101bd8ba8642942dcc6cb1d9547` |
| `Raw JSON with LF` | `7bfb8a5c359ea36bc31e989133a278e58917c2dc5a482ca1205b269fb09dcef9` | `d6eabbe1985cdbb63c5a1db0faefa8e2821df4b05be96286cfd204eb7c39ebda` |

The raw digest covers the final LF. Compact JSON uses sorted keys and
comma and colon separators without spaces. The 136-file workspace map
derived from the detached base and overlay uses sorted keys and default
JSON spacing. Its digest changed from
`1a90badc51abff2352a854366852de1d9c00289edb840fb67279fbb28baf75fe` to
`c4275cdcd9e58666787bf5d480834eb3568e6b9f2b80281acb4b1391aa528f4f`.

Verified all seven entries of `scripts/preview-source-pins.json` and its
Rust binding in `src/portfolio_activity.rs`. Manifest SHA-256
`5b58774351a7daba1b764699cabc61f5a1ca9b640f4f316786def8a901c8f6e2`.

## Reproduction

Use `nix develop --no-update-lock-file` in STAR/FLUX with locked Python
3.14.7, Git 2.55.0 and a disposable HOME. Set EVE_CHECKOUT to the canonical
trusted original. The source preflight reported 34 additions and two
replacements relative to Git, distinct from the three changes since the
previous overlay.

```sh
python3 -IB scripts/prepare-preview.py --preflight --eve "$EVE_CHECKOUT"
for suite in remote-preflight validate-host preview-workspace prepare-preview; do
  EVE_CHECKOUT="$EVE_CHECKOUT" python3 -IB "scripts/test-$suite.py" -v || exit 1
done
cargo fmt --all -- --check
```

All 67 tests passed, including both optional EVE cases. The totals were
7 remote preflight, 6 host validation, 18 workspace and 36 preparation tests.
Source preflight and Rust formatting passed.

Both slots used disposable detached worktrees. The actual checker, shell,
supervisor, snapshot, diagnostics and log filter ran with simulated desktop,
Nix dispatch, Gradle, APK, device and installation boundaries. The replay
covered selected edits, missing approval, stale and ambiguous ownership,
busy controls, rejected disruptive tests, 64 filtered events, exit 17 for
unit and update, private result and log paths, and explicit recovery on
the same parent. No deployment, SDK, license acceptance or live device test.
The isolated offline Cargo test could not resolve the locked starcore Git
revision `15c5cd439a284cd2fbd0fc8ca539077ac2cc6848`.
