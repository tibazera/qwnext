// Vulkan 1.3 world renderer (M2). Offscreen for now: renders into its own colour/depth target and reads it back.
// The window path (SDL3 swapchain) reuses the same draw code later.
#pragma once
#include <atomic>
#include <array>
#include <cstdint>
#include <memory>
#include <string>
#include <vector>
#include "render/camera.h"
#include "render/fx.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"

namespace qw {

// What the main thread is at, for the note of a freeze (app/freeze.h). Always a literal.
inline std::atomic<const char*> gDoing{"starting"};
struct Doing {  // for as long as this lives
    explicit Doing(const char* what) : before(gDoing.exchange(what, std::memory_order_relaxed)) {}
    ~Doing() { gDoing.store(before, std::memory_order_relaxed); }
    Doing(const Doing&) = delete;
    const char* before;
};

// One alias model instance to draw this frame.
struct DrawEntity {
    int model = -1;      // alias model handle from Renderer::loadModel, or -1
    int brush = -1;      // BSP submodel index (1.. for "*1"...), used when model is -1
    uint32_t pose = 0;   // from mdlPose; for a brush the entity's frame: not 0 shows the other set of animated textures
    uint32_t pose2 = 0;  // the pose before it; drawn blended by lerp (1 = pose only)
    float lerp = 1;
    float origin[3] = {0, 0, 0};
    float angles[3] = {0, 0, 0};  // pitch, yaw, roll as the entity carries them (Quake convention)
    float light = 1.0f;  // flat light level, 1 = texture as is
    bool fullLight = false;  // that level whatever lights are near (fullbright skins)
    int skin = -1;       // alias models: a skin from createSkin in place of the model's own, -1 = own
    bool inHand = false;  // the weapon of the view: squeezed into the nearest 0.3 of the depth range, so no wall cuts it
    uint8_t stands = 0;   // pictures of items: 0 flat to the camera, 1 upright, 2 upright and turned to the eye, 3 upright with its own yaw
    float length = 1;     // stretches the model along its own x
    float size = 1;       // makes all of it larger, the same in every direction
    int outline = -1;     // 0xRRGGBB of the line around it (setOutline says how wide), -1 = none
    int xray = -1;        // 0xRRGGBB, blended over the world where the world hides it, -1 = none
    int shell = -1;       // 0xRRGGBB of a wide bright line around it, wins over outline (gl_powerupshells), -1 = none
    bool hull = false;    // a box around something of the world: only its shell is drawn
    bool shaded = false;  // its light comes from a side (setModelShade)
    float glow = 1;       // below 1 less of the extra light that fullbright texels have with bloom (0 = none)
    float alpha = 1;      // below 1 an alias model is see-through, drawn after all that is solid
};

// One particle: a small camera-facing square in a palette colour, depth tested (GLQuake gl_particles).
struct DrawParticle {
    float origin[3] = {0, 0, 0};
    uint8_t color = 0;  // palette index
};

// A dynamic light (Quake dlight): adds (radius - distance) luxels to lit surfaces and to alias models in reach.
struct DrawLight {
    float origin[3] = {0, 0, 0};
    float radius = 0;
    float color[3] = {1, 1, 1};  // multiplies what the light adds
};

// 2D overlay drawn on top of the scene (HUD, menus; also the target of a future RmlUi backend).
// Pixel coordinates from the top-left, premultiplied RGBA8 colours, triangles.
struct OverlayVertex {
    float pos[2];
    uint8_t color[4];
    float uv[2];
    float z = 0;  // 0 near to 1 far, for draws with depth
};
struct OverlayDraw {
    uint32_t firstIndex = 0, indexCount = 0;
    int texture = -1;           // from createOverlayTexture; -1 = plain white
    float translate[2] = {0, 0};
    bool scissor = false;
    int clip[4] = {0, 0, 0, 0};  // x, y, width, height in pixels when scissor is set
    // Gradient (RmlUi shaders): mode[0] 0 = textured, 1 = linear, 2 = radial, 3 = conic; mode[1] repeating;
    // mode[2..3] first stop and stop span. geo: linear p0, p1-p0; radial centre, radii; conic centre, angle.
    // The texture is then the 256x1 colour ramp, looked up per pixel.
    float mode[4] = {0, 0, 0, 1};
    float geo[4] = {0, 0, 0, 0};
    enum Depth : uint8_t { Flat, First, With } depth = Flat;  // First forgets the depth inside clip, With goes on with it. Textured only.
    float alpha = 1;                                          // textured draws
};
struct Overlay {
    std::vector<OverlayVertex> vertices;
    std::vector<uint32_t> indices;
    std::vector<OverlayDraw> draws;
};

struct RendererOptions {
    bool validation = false;  // Khronos validation + synchronization validation; any message counts as an error
    int device = -1;          // which card, in the order of gpuNames; -1, or one that cannot: the best
    std::vector<std::string> instanceExtensions;  // e.g. what SDL_Vulkan_GetInstanceExtensions asks for
};

struct Staged { virtual ~Staged() = default; };  // made by Renderer::stage*, opaque

class Renderer {
public:
    // Returns nullptr and fills err if Vulkan 1.3 with dynamic rendering is unavailable.
    static std::unique_ptr<Renderer> create(const RendererOptions& opt, std::string& err);
    virtual ~Renderer() = default;

    // Frees the world and every model; frames then show only the overlay (a source switch, before the new map).
    virtual void unloadWorld() = 0;
    // Uploads the world mesh, its textures (converted with the 768-byte Quake palette) and the lightmap atlas.
    // ready: per texture, what stageTexture made of it, or nothing.
    virtual bool loadWorld(const BspWorld& world, const LightmapAtlas& atlas, const std::array<uint8_t, 768>& palette,
                           std::string& err, const std::vector<std::shared_ptr<Staged>>& ready = {}) = 0;
    // The costly half of loadModel, createSkin and loadWorld's pictures (GPU memory, copies): from any thread, while frames
    // are drawn. The result goes to those calls as `ready`, once; dropped instead, it frees itself. Null if it failed: the
    // call then does it all, and says what is wrong.
    virtual std::shared_ptr<Staged> stageModel(const MdlModel& model, const std::array<uint8_t, 768>& palette, const Picture* skin) = 0;
    virtual std::shared_ptr<Staged> stagePicture(const Picture& picture) = 0;
    // Takes a model or a skin back out of the world that is about to go, as something staged for the next one: nothing is read or
    // copied again. Null if there is none; its old handle is dead.
    virtual std::shared_ptr<Staged> reclaimModel(int model) = 0;
    virtual std::shared_ptr<Staged> reclaimSkin(int skin) = 0;
    // Starts the copy of a staged texture before the loadWorld that takes it, so that they do not all hold one frame.
    virtual bool sendAhead(Staged& staged, std::string& err) = 0;
    virtual std::shared_ptr<Staged> stageTexture(const WorldTexture& texture, const std::array<uint8_t, 768>& palette) = 0;
    // Uploads an alias model (all poses) and returns its handle, or -1 with err set.
    // skin: a picture in place of the model's own first skin, of any size.
    virtual int loadModel(const MdlModel& model, const std::array<uint8_t, 768>& palette, std::string& err, const Picture* skin = nullptr,
                          const std::shared_ptr<Staged>& ready = nullptr) = 0;
    // Re-uploads the lightmap atlas pixels (lightstyle animation).
    // A second skin for a loaded model (same size as its own): player colours. Returns a skin handle or -1 with err.
    // Skins live until the world is unloaded; updateSkin rewrites one in place, so a fixed set of them is reused.
    virtual int createSkin(int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& palette, std::string& err) = 0;
    virtual int createSkin(const Picture& skin, std::string& err, const std::shared_ptr<Staged>& ready = nullptr) = 0;
    virtual bool updateSkin(int skin, int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& palette, std::string& err) = 0;
    // Rows [first, last) of the atlas; the next frame carries them to the GPU, nothing waits.
    virtual bool updateLightmap(const LightmapAtlas& atlas, std::string& err, uint32_t first = 0, uint32_t last = UINT32_MAX) = 0;
    // Renders one frame and returns tightly packed RGBA8 rows, top row first.
    virtual bool renderOffscreen(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, std::vector<uint8_t>& rgba,
                                 std::string& err, const Overlay* overlay = nullptr) = 0;
    // Window path. The caller creates the surface (SDL_Vulkan_CreateSurface) on vkInstance() and hands it over;
    // the renderer owns it from then on. present() draws exactly like renderOffscreen, then blits the image to the
    // swapchain (so captures and the window share one draw path). Width/height are the drawable size in pixels;
    // 0 (minimised) skips the frame.
    // Split screen: the picture is cut into 1 + others.size() parts (viewPart) and the camera of the frame gets the first.
    // Lights, particles and effects are the same in all. Stays until changed; at most 3.
    struct View {
        Camera cam;
        std::vector<DrawEntity> entities;
    };
    virtual void setViews(std::vector<View> others, const SplitLook& look = {}) = 0;
    virtual void* vkInstance() const = 0;  // VkInstance
    virtual bool attachSurface(uint64_t surface, std::string& err) = 0;  // VkSurfaceKHR
    virtual bool present(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height,
                         std::string& err, const Overlay* overlay = nullptr) = 0;
    // Overlay textures live until released or the renderer goes away (not tied to the world). -1 on failure.
    virtual int createOverlayTexture(const uint8_t* rgbaPremultiplied, uint32_t width, uint32_t height, std::string& err, bool tiles = false) = 0;
    virtual int createOverlayTexture(Staged& picture, std::string& err) = 0;  // from stagePicture
    virtual void releaseOverlayTexture(int handle) = 0;

    // Validation messages seen so far (always 0 without validation).
    virtual unsigned validationMessages() const = 0;
    // Mean time the GPU spent drawing a frame so far, in microseconds; 0 = the device cannot tell.
    virtual double gpuMicros() const = 0;
    virtual bool readsBc7() const = 0;  // Picture::packed may be used
    virtual uint64_t videoMemory() const = 0;  // bytes the card has
    // V-sync on: FIFO (always supported). Off: MAILBOX, else IMMEDIATE, else FIFO. Takes effect on the next present.
    virtual void setVsync(bool on) = 0;
    // V-sync off without tearing (vid_tearfree): each refresh shows the newest whole frame and the game never waits (MAILBOX).
    virtual void setTearFree(bool on) = 0;
    virtual bool tearFreeAvailable() const = 0;
    virtual void setFxaa(bool on) = 0;  // vid_framebuffer_fxaa: jagged edges smoothed in the finished 3D picture, below the HUD
    // r_fsr. 1: AMD FSR 1 enlarges and sharpens a 3D scene drawn below 100 percent. 2: AMD FSR 2 builds it from several frames, and
    // smooths the edges at 100 percent too, in place of MSAA and FXAA; with several views, or on a card that cannot, it is 1.
    virtual void setFsr(int mode) = 0;
    // Low latency, 0 to 2: how few frames may wait for the GPU when the input is read (3, 2, 1), and from 1 on the driver's own
    // (AMD Anti-Lag 2, VK_AMD_anti_lag). inputPoint() goes right before the input is read: the waiting is done there.
    virtual std::string gpuName() const = 0;
    virtual std::vector<std::string> gpuNames() const = 0;  // every card of the computer; "" for one without Vulkan 1.3
    virtual bool lowLatencyAvailable() const = 0;
    virtual bool dlssAvailable() const = 0;  // setFsr(3)
    virtual void setLowLatency(int level) = 0;
    virtual void inputPoint() = 0;
    // From here on, for each frame: ms from its inputPoint to the end of its work on the GPU. Null = no longer. Nothing comes
    // without VK_EXT_calibrated_timestamps.
    virtual void measureDelay(std::vector<float>* into) = 0;
    // 3D scene drawn at percent (25..100) of the target size and scaled up (nearest); the overlay stays at full size.
    virtual void setRenderScale(int percent) = 0;
    // r_msaa samples per pixel for the 3D scene (1 = none) and r_anisotropy for its textures (1 = none); both are lowered to
    // what the device can. pixels: texels keep their hard edges up close; skip: world textures leave out that many of their
    // sharpest levels (0..3). Cheap when nothing changes.
    virtual void setSmoothing(int msaa, int anisotropy, bool pixels = false, int skip = 0) = 0;
    // Particles for the next present/renderOffscreen (kept until replaced). Needs a loaded world (palette texture).
    virtual void setParticles(std::vector<DrawParticle> particles) = 0;
    // QWNext effects (render/fx.h): adds particles, which then live on the GPU until they die. clear drops the live
    // ones first. clock is the time to draw at, on the scale of FxParticle::born; it applies to the next frames.
    virtual void addFx(const std::vector<FxParticle>& fresh, float clock, bool clear) = 0;
    // fov_natural: strength of the Panini projection, 0 to 1 (0 = off), and how much larger than the window the scene is drawn
    // so that its middle, which grows, stays sharp. Not with several views.
    virtual void setWide(float strength, float larger) = 0;
    // r_bloom: the 3D scene in floating point, with light above 1 (fire, sparks, fullbright texels) glowing. 0 = off.
    // keeps: what is brighter than the screen stays in its color instead of burning to white (r_bloom_tonemap).
    virtual void setBloom(float strength, bool keeps = false) = 0;
    // Dynamic lights for the next present/renderOffscreen (kept until replaced); the first 32 are used (MAX_DLIGHTS).
    virtual void setLights(std::vector<DrawLight> lights) = 0;
    virtual void setGamma(float g) = 0;
    struct Fog { int model = -1; float start = 0, end = 0, density = 0, sky = 0; int rgb = 0; };  // model: -1 none, 0 linear, 1 exponential, 2 squared
    virtual void setFog(const Fog& f) = 0;
    virtual void setShadows(const std::vector<std::array<float, 4>>& s, float dark = 1) = 0;  // round ones on the floor under these points, at most 32: x y z radius
    virtual void setCaustics(float strength) = 0;  // moving light on walls and floors under water, 0 = none
    virtual void setModelShade(int mode) = 0;  // DrawEntity::shaded: 0 the same light on every side, 1 smooth, 2 in facets
    virtual void setMapLight(float times) = 0;  // gl_modulate: what the light baked in the map is multiplied by
    virtual void setContrast(float c) = 0;  // v_contrast: what the scene is multiplied by, 1 = as it is
    virtual void setFastSky(bool on) = 0;
    // Six square pictures of size x size RGBA8, one after the other: ft, bk, up, dn, rt and lf, the order of a cube's faces (loadSkybox); size 0 = none.
    virtual void setSkybox(const uint8_t* faces, uint32_t size) = 0;
    virtual void setSky3d(bool on) = 0;  // r_sky3d: clouds with volume (render/sky.h) in place of Quake's two moving layers
    // Floors and ceilings, walls: without texture. A colour is 0xRRGGBB, -1 the average of each texture.
    virtual void setDrawFlat(bool floors, bool walls, int floorColor, int wallColor, int mode = 0) = 0;  // mode 0 plain, 1 the texture in that colour, 2 only how bright it is
    // QWNext water ("*" textures but lava, slime and teleporters) at this opacity; 0 = Quake's own opaque liquid.
    virtual void setRefraction(int mode) = 0;  // see-through water: 0 a plain sheet, 1 bends what is behind it and foams at its edge, 2 also mirrors the scene
    virtual void setWater(float alpha) = 0;
    // Own colours, linear 0..1 RGB, for water, slime, lava, teleporters and sky; all zero = as the map has them.
    // gl_outline: how wide the lines are, in pixels, around the models that ask for one and along the map's edges (0 = none).
    virtual void setOutline(float models, float world, int worldColor) = 0;
    virtual void setMapColors(const std::array<std::array<float, 3>, 5>& colors) = 0;
    virtual void setFastTurb(bool on) = 0;  // r_fastturb: liquids without the warp, one colour  // r_drawflat: plain world surfaces in their texture's average colour  // r_fastsky: sky surfaces in one flat colour  // 3D scene output ^ g (1 = as is, lower = brighter)
    // Waits for the device; false if it never went idle (then teardown leaves every Vulkan object, surface included).
    virtual bool settle() = 0;
};

// Palette index to RGBA: rgb from the palette, alpha 255 for the fullbright range (224..254), 0 otherwise.
// Index 255 is transparent in Quake but drawn as a colour on world surfaces, as in the original renderer.
std::vector<uint8_t> paletteToRgba(const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& palette);

}  // namespace qw
