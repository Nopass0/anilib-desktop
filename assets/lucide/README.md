# Lucide assets for AniLib Native

These SVG masks are derived from the exact archive used by AniLib Tauri
(main at `4a0e1d28009fb2c7f688c3b4555dda5edd585a47`):
[lucide-react 1.69.0](https://registry.npmjs.org/lucide-react/-/lucide-react-1.69.0.tgz).

Archive integrity (SHA-512 SRI, from the stable client lockfile):

```
sha512-UTFECm4yEgkgMN0kfLuxWcmlk+4u02Jrqehgk3ZXRx/Ud68OpP7hjkp67bvkBHmIpMaZCIveF1QDYeupO7XmYQ==
```

The geometry and SVG attributes of each shape come from the matching
`dist/esm/icons/<name>.mjs` module's `__iconData.node`. React-only `key`s are
omitted. The masks have a white stroke for GPUI tinting, and use stroke width
1.75 and round joins/caps, matching the stable CSS and Lucide defaults. The
`copy-mirrored` mask follows the stable caption's horizontal reflection. The
`*-filled` masks follow the stable rating and play icons' filled variants.
The native alias-to-file inventory is in `src/ui/icons.rs`.

The upstream archive's complete ISC and Feather MIT notices are in [LICENSE](LICENSE).
Keep this file with redistributed SVGs.
