# C3-final / Counterform

[Identity sheet](sheet.png) · [Side-by-side comparison](before-after.png)

## Mark and colour

The two Counterform planes retain C3's paths, proportions and placement in the signatures, cards and all icons from 32 px upward. The 32 px PNG is byte-identical to C3. On a charcoal tile or signature ground (#222222), the upper plane and lettering use #ededed and the lower plane uses focus blue #6aa8ff. On the light signature ground (#f3f3f3), the upper plane and lettering use #222222 and the lower plane uses #0057d2.

The rim follows the **tile's own ground**. Every outlined tile is charcoal, so its rim uses #6aa8ff even on a light taskbar. The 16, 24 and 32 px Windows tiles remain rimless. The outlined Windows sizes and macOS retain their original stroke widths and corner radii.

Single-ink signatures use #141414 on #f5f5f5 or the reverse. The standalone mono mark and wordmark use #141414 on transparency. The comparison's historical C3 column reproduces the original warm mono proofs. The sheet and final production artwork use the neutral mono palette.

## Small-size drawing and proof

The 16 and 24 px icons have independent paths drawn in native pixel coordinates. Their flat edges, endpoints and control points sit on integers. The rising curve retains antialiasing. At 16 px the planes extend from x=1 to 15 and y=2 to 14. At 24 px they extend from x=2 to 22 and y=3 to 21. The leading edge of the upper plane and the trailing edge of the lower plane retain the original stagger.

| Native size | C3 solid channel | Final solid channel |
|---|---:|---:|
| 16 px | 2 px | 3 px |
| 24 px | 3 px | 4 px |
| 32 px | 5 px | 5 px |

Counts are fully charcoal pixels between the two solid plane colours on the center column. The sheet shows the 32 px active icon followed by the 16 and 24 px icons on each taskbar. The comparison repeats all three at 1:1 and enlarges their rendered pixels exactly 4×. View the comparison at 100% for the native-size check.

## Lettering

The nine original outline glyphs retain their cap height, baseline and terminals. The L–U, I–N, X–I and I–S advances decrease by 1.5, 1.5, 2 and 1.5 design units respectively. The M is 96% of its former width. The complete word shortens by 9.5 units, about 4.2%. The horizontal signatures retain their mark-to-type anchor. The stacked signatures and standalone wordmark recenter the shorter line. The same lettering appears on both cards and on the sheet.

## Release cards

The headline, lockup, rule and wave-field boundary retain their positions. Three broad, unstroked waves follow contours selected from C3's nineteen outlined bands. From light to dark the field uses #b5d0f5, #9cc3f8, #7094c4 and #446189. The intermediate blue softens the transition into the darkest band. The badge retains its dimensions and internal type placement. Its right edge aligns with the rule, with equal right and bottom insets of 88 px on the splash and 70.4 px on the social card.

## Contrast

Ratios use WCAG sRGB relative luminance for solid swatches. The tile supplies the separating channel on either taskbar.

| Foreground / background | Ratio |
|---|---:|
| Neutral mono ink / neutral mono ground, either polarity | 16.90:1 |
| Light plane, wordmark or badge text / charcoal | 13.59:1 |
| Focus blue plane or rim / charcoal | 6.56:1 |
| Charcoal lettering / light signature ground | 14.34:1 |
| Light-ground blue / light signature ground | 5.75:1 |
| Light plane / focus blue plane | 2.07:1 |
| Light plane / dark taskbar (#242527) | 13.10:1 |
| Focus blue / dark taskbar | 6.32:1 |
| Charcoal tile / light taskbar (#e6e7e6) | 12.83:1 |

## Exports

All PNGs were rendered with rsvg-convert. The seven ICO frames embed the native 16, 24, 32, 48, 64, 128 and 256 px PNGs. Other exports include the 512 px Windows icon, 1024 px macOS icon, 1600 × 900 splash, 1280 × 640 social card and 2280 × 4096 identity sheet. All SVG sources, including the comparison, are in svg/.

LUMINEXIS uses custom path lettering. The original supporting type is Inter Regular by Rasmus Andersson. [Inter licence](https://github.com/rsms/inter/blob/master/LICENSE.txt)

## Status

Approved by the owner on 2026-12-21 as the LUMINEXIS identity. It was chosen from four options, A-D, by Astra after
two blind judging rounds (Terra and Claude Opus): C3 won all four final verdicts, and C3-final applies the judges'
fixes. The app icon, splash/About card and installer assets come from these files. The originality check was visual
only; a formal trademark search is still open.
