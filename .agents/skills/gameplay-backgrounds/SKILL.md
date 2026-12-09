---
name: gameplay-backgrounds
description: Generate and review Vellum gameplay floor art that follows the table camera and leaves cards and controls legible. Use when adding or revising a battlefield background.
---

Use ImageGen to make a flat overhead floor plan with diffuse light, continuous low-contrast material under the play area, and flush details such as moss, copper inlay, or worn engraving along the margins. Use `just client tree` on a crowded combat frame, an early Dandân turn, and a view with a spell or ability on the stack to find where details can sit. Leave room for full rows and hands, both kinds of piles, and the lower-right prompt. Raised scenery can make cards look as if they intersect the ground.

Vellum's renderer maps a 1600 × 942 floor texture to the table plane, from x = −620 to +620 mm and y = +370 to −360 mm, with the far side at the top of the PNG. The live camera applies perspective to the texture and cards together. The desktop profile tilts 27° from straight down and uses a 24.29° vertical field of view. For a desktop preview, project this rectangle through the camera from `data/client/profiles/desktop.json` using the fitted view-projection matrix, as `kit_space::camera::Camera` does. Use the same projection in reverse if preparing texture art from a 16:9 review plate. Check the art on gameplay in desktop and phone views before adding the PNG to `client/crates/vellum_render/assets/tabletops/`.
