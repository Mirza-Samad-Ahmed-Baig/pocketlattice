# Contributing

## Contributing a measurement

Run PocketLattice, follow the four steps, and attach the results file from the Share step to a
["Share a measurement"](../../issues/new?template=results.yml) post. One file per phone is enough.
Measurements from older and low-cost phones are especially useful.

## Contributing code

* `src/` is the local server (Rust). `web/` is the interface: plain HTML, CSS and JavaScript with no
  build step, loading nothing from the network. `native/` is the benchmark that runs on the phone.
* Run `cargo test` before opening a pull request. To exercise a whole run without a phone, see
  "Tests" in the README.
* Anything that changes what is read from the phone or written to the results file must be reflected
  in the README's table, in SECURITY.md and in the Share step of the interface.
* The pictures in `docs/` are regenerated with `tests/make_docs.py`, the banner and social preview with `tests/make_brand.py`.

## Reporting a problem

Open a ["Report a problem"](../../issues/new?template=bug.yml) post with the phone model, your
operating system, and what the Connect or Measure step showed. Please do not attach a results file to
a bug report unless you are happy for it to be public.
