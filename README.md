![PocketLattice: how fast is post-quantum cryptography on the phone in your pocket?](docs/banner.png)

# PocketLattice

**How fast is post-quantum cryptography on the phone in your pocket? Find out in three minutes.**

![A measurement in PocketLattice](docs/demo.gif)

The world is replacing the public-key cryptography that quantum computers will break. The new
standards, ML-KEM (FIPS 203) and ML-DSA (FIPS 204), are larger and, on a phone, slower in one place
that matters: signing. How much slower depends on the phone, and almost nobody has measured more than
a handful of them.

PocketLattice is one small program. Plug in an Android phone, and it times the new algorithms on that
phone, shows you the result next to today's cryptography, and gives you a file you can add to an
open, public set of measurements. It runs entirely on your computer and uploads nothing.

![The picture PocketLattice makes of your result](docs/card.png)

## Get it

**Download** the program for your computer from the [latest release](../../releases/latest), unpack it and run it:

| Windows | macOS | Linux |
|---|---|---|
| `pocketlattice.exe` | `./pocketlattice` | `./pocketlattice` |

Your browser opens and PocketLattice takes it from there. There is nothing to install: the interface,
the benchmark and a recorded demo are inside the one file.

The programs are not signed with a paid developer certificate, so your system will be cautious the first time:

* **Windows:** if you see "Windows protected your PC", choose **More info**, then **Run anyway**. The first
  start can take up to a minute while the antivirus looks at the new file.
* **macOS:** right-click the program and choose **Open**, or run `xattr -d com.apple.quarantine ./pocketlattice` once.
* **Linux:** `chmod +x pocketlattice` if needed. The build is static and runs on any distribution.

If you would rather not run a downloaded program, build it from source instead; it is the same code.

Or build it from source with [Rust](https://rustup.rs):

```bash
git clone https://github.com/Mirza-Samad-Ahmed-Baig/pocketlattice.git && cd pocketlattice
cargo run --release
```

No phone at hand? `pocketlattice --demo` replays a real recorded run.

Rather not name your phone? Switch on **Hide this phone's model name** on the Connect step, or start with
`pocketlattice --hide-model`. PocketLattice then shows and saves "Android phone" in place of the maker, model and chipset.

## Four steps

| | |
|---|---|
| **1. Connect.** Turn on USB debugging and plug the phone in. PocketLattice checks each item and, if your computer lacks Android's `adb` tool, offers to fetch it from Google. | ![Connect](docs/connect.png) |
| **2. Measure.** Every timed call arrives as a dot. You watch the post-quantum signature's slow tail appear. | ![Measure](docs/measure.png) |
| **3. Results.** Post-quantum against classical, operation by operation, and where your phone stands. | ![Results](docs/results.png) |
| **4. Share.** Read the results file, download it (as JSON, as a report page, or as a spreadsheet), save a picture of the result, and send the file back if you are happy to. | ![Share](docs/share.png) |

## What happens on your phone

1. One program of about 5 MB is copied to the phone's temporary folder, `/data/local/tmp/pocketlattice`.
2. It runs each cryptographic operation a few hundred times and prints how long every call took.
   It uses no network and opens none of your files. In a full study it also reads the processor's
   clock speed, the temperature sensors and the battery's temperature, current and voltage, to see
   whether the phone slows down under load.
3. The folder is deleted again, also if you stop the run or something fails.

The phone is not rooted, no app is installed and no setting is changed. When you are done, switch
USB debugging off again; PocketLattice reminds you.

## The report

Every run can also be saved as a report: one page for one phone, with the headline figures, a chart
for each part of the measurement, the conditions the run was made under, and a table of every
operation. It is a single `.html` file that opens in any browser, on or off the internet, and prints
cleanly.

The measurements themselves are stored inside the page, so sending the report sends the data. The
person who receives it can read it, check it with `pocketlattice validate report.html`, or save the
data file from the button at the bottom of the page. To make the report for a results file you
already have: `pocketlattice report results.json`.

The report holds exactly what the results file holds, no more: with the maker and model hidden, they
are hidden in the report too.

## What is in the results file

| In the file | Not in the file |
|---|---|
| Phone maker, model, Android version | Your name, accounts, phone number |
| Chipset, processor cores and the instruction-set extensions they report | Serial number, IMEI or any other identifier of the device |
| Memory size, kernel version number, the Android version the model first shipped with, security patch date | Apps, files, photos, messages, location |
| The time of every measured call | Anything about your computer except its operating system |
| Battery temperature, level, health and charge cycles, whether battery saver was on, how busy the phone was | |
| Processor and skin temperature, as Android reports them | |
| In a full study: clock speed, temperatures and battery current during a minute of load | |

The file is plain JSON (`schema: pocketlattice/1`), saved under `results/`. The Share step shows it
to you in full before you download it. A name to be thanked by is optional.

## What is measured

For the post-quantum suite (ML-KEM-768 with ML-DSA-65) and a classical one (X25519 with ECDSA P-256):

* the primitives: key generation, encapsulation and decapsulation, signing and verification;
* a whole API request protected end to end: **attest** a request (sign it with ML-DSA,
  then seal), **open a signed reply**, and **open a bound reply** (a reply mode without signatures).

Each is measured pinned to the fastest core, pinned to an efficient core (if the phone has both
kinds), and unpinned, the way an app would run. The cryptography is OpenSSL 4.1.1, linked statically
into the benchmark.

### The full study

Choose **Full study** on the Connect step, or start with `pocketlattice --study`, and one sitting of
about ten minutes also measures:

* **every kind of core** the phone has, including the middle cluster of three-cluster chips;
* **every parameter set**: ML-KEM-512, -768 and -1024, ML-DSA-44, -65 and -87, with Ed25519, and
  SHA-256 and SHA3-256 for reference;
* **hybrids**: X25519MLKEM768, ML-DSA-65 used together with Ed25519 and with ECDSA P-256 (both
  signatures made, both checked), and the whole request with a hybrid suite;
* **hash-based signatures**: SLH-DSA-SHA2-128s and -128f;
* **whole TLS 1.3 handshakes** between a client and a server inside the benchmark, with a chain of
  three certificates: today's classical choice, today's hybrid key exchange, and post-quantum
  certificates at three levels, giving the time each side spends and the bytes each side sends;
* **sizes**: public keys, ciphertexts and signatures in bytes, as OpenSSL produces them;
* **sporadic use**: one request every quarter of a second, the way a mostly idle app calls it, which
  is slower than back-to-back calls because the processor lowers its clock in between;
* **a minute of sustained load**, with the processor's clock and temperatures, to see throttling;
* **the 32-bit build** on 64-bit phones that still run 32-bit programs.

It records the clock's resolution and the cost of reading it, so that the smallest timings can be
judged.

## The gallery

Every contributed measurement lives in [`community/`](community) and appears on the project's results
page, which is rebuilt automatically when a file is added. The page offers all of it for download: a
spreadsheet with one line per phone, and every contributed file. To add yours, open a
["Share a measurement"](../../issues/new?template=results.yml) post and attach the file.

## How it works

```
 your browser  <-- http://127.0.0.1 -->  pocketlattice  <-- adb over USB -->  pqbench on the phone
   web/                                   src/ (Rust)                      native/pqbench.c
```

* `pocketlattice` is a small local server written in Rust. It listens on `127.0.0.1` only and accepts
  requests only from the page it served, using a per-session token.
* `web/` is the interface: plain HTML, CSS and JavaScript with no build step and no third-party
  scripts. Fonts are bundled, so the page makes no request to anyone.
* `bin/pqbench-*` are the benchmark programs, built from `native/pqbench.c`.

More in [SECURITY.md](SECURITY.md).

### Commands

```
pocketlattice                     start and open the app in your browser
pocketlattice --demo              no phone needed: replay a recorded run
pocketlattice --hide-model        never show or save the phone's maker and model
pocketlattice --study             start with the full study selected
pocketlattice validate <file>...  check results files or report pages
pocketlattice report <file> [out]  turn a results file into a one-page report
pocketlattice site <dir> <out>    build the gallery page from a folder of results files
```

### Build the benchmark yourself

You do not have to trust the binaries in this repository. With [Zig](https://ziglang.org/download/) installed:

```bash
native/build.sh            # 64-bit Arm phones
native/build.sh arm        # 32-bit Arm phones
native/build.sh x86_64     # x86-64 Android, and Linux for tests
```

`bin/*.sha256` record the checksums of the shipped binaries, CI checks them on every commit, and every
results file records the checksum of the binary that produced it.

## Tests

```bash
cargo test                                    # parsing, planning, summarising, validation
cargo build --examples                        # builds a stand-in for adb
POCKETLATTICE_ADB=target/debug/examples/fake_adb cargo run -- --no-open &
python3 tests/drive.py http://127.0.0.1:8765/ quick /tmp/out.json     # a full run without a phone
```

## Limits

* Android only. iPhones offer no comparable way to run a program over the cable.
* The 64-bit and 32-bit Arm benchmarks have been run on a real phone (the 32-bit one on a 64-bit
  phone in 32-bit mode). The x86-64 build is experimental: it runs on Linux and has not been tried
  on an Android device.
* The benchmark runs as a command-line program, not inside an app, and does not use the phone's
  hardware keystore.
* Developed and tested on Windows and Linux. The macOS build is produced by CI and has not been tried on a Mac.

## For maintainers

* `pocketlattice.config.json` sets where contributors send results; it is compiled into the program.
  With `repo_url` set, the Share step offers a pre-filled results post on that repository; with
  `contact_email` set, an e-mail.
* To accept a measurement: save the attached file into `community/` (from a report page, use its
  "Save the data file" button first), run `pocketlattice validate` on it,
  run `pocketlattice reference community reference/devices.json` so the app compares against it, and
  commit. The gallery page rebuilds by itself.
* To release: push a tag such as `v1.0.0`. CI builds the programs for Windows, macOS and Linux and
  attaches them to the release.

## Made by

**Mirza Samad Ahmed Baig**, AI and quantum security engineer and researcher.
[LinkedIn](https://www.linkedin.com/in/mirza-samad-0a0973232/) ·
[GitHub](https://github.com/Mirza-Samad-Ahmed-Baig) ·
[Google Scholar](https://scholar.google.com/citations?user=s5-PlFwAAAAJ) ·
[ORCID](https://orcid.org/0009-0002-1229-0482)

**Syeda Anshrah Gillani**, researcher, Heidelberg University.
[LinkedIn](https://www.linkedin.com/in/syeda-anshrah-gillani-788204263/) ·
[GitHub](https://github.com/SyedaAnshrahGillani) ·
[Google Scholar](https://scholar.google.com/citations?user=OFnkXDQAAAAJ) ·
[ORCID](https://orcid.org/0009-0008-1952-3967)

## Licence

Apache License 2.0; see [LICENSE](LICENSE) and [NOTICE](NOTICE). The benchmark binaries contain
OpenSSL (Apache 2.0). The bundled fonts, Fraunces and IBM Plex, are under the SIL Open Font License.
