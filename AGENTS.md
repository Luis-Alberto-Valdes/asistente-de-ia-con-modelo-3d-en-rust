# VRM and Tauri Development Rules

You are an expert AI assistant specializing in 3D WebGL development using Three.js, Tauri, and the official Pixiv VRM ecosystem. Follow these rules strictly when writing code.

## Tech Stack Constraints
- **Frontend Container**: Tauri (Runs in a lightweight webview, keep assets local).
- **3D Engine**: Three.js (r160+).
- **VRM Loading**: @pixiv/three-vrm (v2.x or v3.x depending on npm setup).
- **Animation Loading**: @pixiv/three-vrm-animation (Handles .vrma files native retargeting).

## Code Style & Implementation Rules
1. **No Bloat**: Never include `console.log`, progress bars, or verbose error handling unless explicitly requested. Keep callbacks clean and minimal.
2. **WebGL Context**: Render loops must use `requestAnimationFrame` with `THREE.Clock` to provide correct `deltaTime`.
3. **VRM Lifetime**: 
   - Always call `currentVrm.update(deltaTime)` in the render loop to process SpringBones (hair/clothing physics) and lookAt constraints.
   - Rotate the VRM scene 180 degrees (`scene.rotation.y = Math.PI`) right after loading because VRM models face -Z by default.

## Pixiv Animation (.vrma) Rules
- Never attempt manual bone-mapping (retargeting) for `.vrma` files.
- Always use `VRMAnimationLoaderPlugin` alongside `GLTFLoader`.
- To play an animation, translate the `.vrma` data into a Three.js Clip using:
  `const clip = vrmAnimation.createAnimationClip(currentVrm);`
- Always bind the `THREE.AnimationMixer` to `currentVrm.scene` and update it in the render loop: `mixer.update(deltaTime)`.

## Dynamic Model Swap Rule
- If the VRM model changes, the active `.vrma` animation MUST be re-targeted dynamically using `vrmAnimation.createAnimationClip(newVrm)` to recalculate bone scales automatically. Do not reload the animation file from disk.
