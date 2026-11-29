# openklic-layers

From a levering's records to what a map draws. Licence MIT.

`openklic-imkl` hands out records as IMKL has them and joins nothing. A map needs the joins: a
cable's line is on the `UtilityLink`s it names, its thema is its `Utiliteitsnet`'s, and its owner
is the `Belanghebbende` that holds that net, through its `Beheerder`. This crate makes those joins
once, for the page, the exports and the Python package alike, and says where it finds nothing
instead of guessing.

`openklic_layers::map(&levering)` gives a `Map`:

- **features**: per drawn feature its `Kind` (which drawing rule of PMKL 3.0 applies), thema,
  net, netbeheerder, `Status` (in use, planned, out of use), shapes and label;
- **netbeheerders**: each with its belangen and whom to call for net information and for damage,
  and whether Kadaster involved it in the melding and whether it delivered;
- **documents**: every letter, precaution document and drawing, with what it belongs to (an
  object, a net, or the netbeheerder as a whole);
- **the melding**: klicnummer, leveringsvolgnummer, the request's facts, and whether the levering
  is complete.

How a kind is drawn (colours, widths, dashes) is left to whoever draws: the page
(`web/js/pmkl.js`) and the exports (`openklic-export`'s `style`).

```rust
let bytes = std::fs::read("Levering_99S0000001_1.zip")?;
let lev = openklic_imkl::read_zip(&bytes, &openklic_imkl::Limits::default())?;
let map = openklic_layers::map(&lev);
for f in &map.features {
    println!("{} {:?} {:?}", lev.features[f.feature].class, f.thema, f.kind);
}
```
