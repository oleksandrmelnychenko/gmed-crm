# RNNoise

Noise suppression for the microphone of a video call. Runs in the browser; no sound leaves it.

- `rnnoise.js`, `fft.js`: the JavaScript translation of [xiph/rnnoise](https://github.com/xiph/rnnoise)
  (commit `70f1d25`) from the npm package `@audio/neural-denoise` 0.8.3
  (`sha512-My15kcrBlfqL78Uhd7mEBk4dVMzs5mXMKTYJtCsRB6kwVTAnZmWI/fOb+eKit8Y4uGw/iugMHWeKtkmEGRuLBA==`).
  Only change: its `weights()` loader is removed, the bytes are
  handed in by `noise-filter.ts`.
- `rnnoise.bin`: the default model of RNNoise (`0a8755f8`) from the same package.
- Licence: BSD-3-Clause, see `LICENSE`.

The package itself is not a dependency: it pulls an ONNX runtime and downloads a second model, which
calls neither need nor may fetch. On 2026-12-16 the output was compared with RNNoise compiled to
WebAssembly (`@shiguredo/rnnoise-wasm` 2025.1.5): identical sample for sample, at half the cost.
