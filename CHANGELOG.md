# Changelog

## 1.2.0

* **The report.** Step 4 can save the run as a report page: one `.html` file for one phone with the
  headline figures, every chart, the conditions of the run and a table of all operations. It opens
  in any browser without the internet and prints cleanly.
* The measurements are stored inside the report, so one file is enough to send.
  `pocketlattice validate` accepts report pages, and the page has a button that saves the data file.
* `pocketlattice report <file> [out]` makes the report for a results file made earlier, by any version.

## 1.1.1

* Processor and skin temperature, as Android's thermal service reports them, are recorded before each
  run and every ten seconds during the sustained-load test. Most phones do not let the debugging
  shell read their temperature sensors directly, so 1.1.0 recorded only the battery's temperature there.
* The sustained-load chart shows the processor's temperature when the phone reports it.

## 1.1.0

* **Full study**, a fourth way to measure (`pocketlattice --study` selects it): every kind of core, every
  ML-KEM and ML-DSA parameter set, Ed25519, hybrids (X25519MLKEM768, ML-DSA-65 with Ed25519 and with
  ECDSA P-256, and a hybrid suite for the whole request), SLH-DSA, whole TLS 1.3 handshakes (time and
  bytes for classical, hybrid and post-quantum choices), sizes in bytes, sporadic use, a
  minute of sustained load with clock speed and temperatures, and the 32-bit build where the phone runs it.
* Five new charts on the Results step for a full study; the spreadsheet export includes the new rows.
* Results files record more of what explains a timing: instruction-set extensions, memory, kernel
  version number, the Android version the model shipped with, battery saver, how busy the phone was,
  the clock's resolution, and the extensions OpenSSL used.
* A warning when battery saver is on.
* Results files of version 1.0 stay valid; the schema is unchanged and the new parts are optional.

## 1.0.0

First release.

* One program for Windows, macOS and Linux with the interface, the benchmark and a recorded demo inside it.
* Guided connection, live measurement, results with three charts, and a results file to share.
* A picture of the result for sharing, and the results as a spreadsheet as well as JSON.
* An option to hide the phone's maker and model on screen and in every file.
* The gallery offers all contributed data for download.
* Benchmarks for 64-bit and 32-bit Arm phones; an experimental build for x86-64 Android.
* `pocketlattice validate` checks results files; `pocketlattice site` builds the public gallery.
