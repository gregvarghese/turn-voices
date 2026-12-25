# Turn Voices

A small command-line program that reads text aloud into WAV files, using the
[Kokoro](https://huggingface.co/hexgrad/Kokoro-82M) voices. It runs on the
processor, works offline and never connects to the internet.

[Turn](https://readwithturn.com) uses it for its natural voices, and anything
else may use it too.

## Get it

Download it from [the latest release](https://github.com/gregvarghese/turn-voices/releases/latest).
There is a build for 64-bit Windows so far. It is a single file with nothing to
install. It isn't code-signed, so Windows may ask you to confirm the first time
you run it. For other systems, [build it](#build-it).

## Use it

You need the voice model, about 350 MB:
[kokoro-multi-lang-v1_0.tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2).
Unpack it, then:

```
turn-voices --model kokoro-multi-lang-v1_0 --text "Hello there." --out hello.wav
```

`--voice N` picks the speaker (3 by default) and `--speed X` the pace, from 0.5
to 2.0. `--help` lists the rest.

### Many lines

Loading the model takes a few seconds. To load it once and then speak many
lines, run:

```
turn-voices --model kokoro-multi-lang-v1_0 --serve
```

It prints one line of JSON when it is ready, or when it can't start:

```json
{"ready":true,"version":"1.0.0"}
{"ready":false,"version":"1.0.0","error":"the voice model is missing dict"}
```

Write one request per line to its standard input. `speed` may be left out, and
the folder of `out` must exist:

```json
{ "id": 1, "text": "Hello there.", "voice": 3, "speed": 1.0, "out": "C:\\audio\\hello.wav" }
```

Each request gets one answer on standard output:

```json
{"id":1,"ok":true}
{"id":2,"ok":false,"error":"there is no voice 99"}
```

Requests are spoken side by side, so answers can come in any order: match them
by `id`. Three at a time suits most desktop computers. Ignore any output that is
not JSON. The program ends when its standard input closes.

## Build it

You need [Rust](https://rustup.rs), and on Windows the Visual Studio C++ build
tools. From this folder:

```
cargo build --release
```

The first build downloads sherpa-onnx's published libraries for your system.
Run Cargo from this folder, because `.cargo/config.toml` holds a setting that
Windows needs. The result is a single file in `target/release`.

It should also build on macOS, for Intel and Apple chips, but that hasn't been
tested yet.

## Licence

Turn Voices is free software under the GNU General Public License, version 3 or
later: see [LICENSE](LICENSE). It has to be, because it contains
[eSpeak NG](https://github.com/espeak-ng/espeak-ng), which works out how words
are pronounced. [NOTICES.txt](NOTICES.txt) lists everything it is built from,
where each part's source code is, and its licence. Each release also carries
copies of that source code.
