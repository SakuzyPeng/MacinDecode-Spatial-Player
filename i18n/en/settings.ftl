## The unified Settings window (src/app/settings_window.rs).

settings-window-title = { -app-name } — Settings

## The four render engines.

engine-saf-hrtf = SAF HRTF
engine-room = Room Renderer
engine-speakers = Speakers / System
engine-windows-passthrough = Windows Object Passthrough
engine-saf-hrtf-summary = Free-field binaural audio with a SOFA dataset and no room reflections.
engine-saf-hrtf-format = Stereo · SOFA
engine-room-summary = Direct sound, early reflections and reverb at the room’s native rate.
engine-room-format = Stereo · MacinRender
engine-speakers-summary = SAF VBAP or Triple Balance for object audio. Discrete channels follow their source layout.
engine-speakers-format = Multichannel · System
engine-windows-passthrough-summary = Sends objects and discrete channels directly to Windows Spatial Audio.
engine-windows-passthrough-format = Objects + LFE · WASAPI
engine-configure = Configure →
engine-select = Select mode
engine-switch-to = Switch to { $engine }

## Sidebar.

settings-nav-render-mode = Render Mode
settings-nav-output = Output & Mode
settings-nav-folders =
    { $count ->
        [one] { $count } folder
       *[other] { $count } folders
    }
settings-nav-windows-passthrough = Object Passthrough
settings-nav-headphones-pose = Headphones & Pose
settings-nav-headphones = Headphones
settings-nav-headphones-bypassed = Bypass
settings-nav-head = Head Tracking
settings-nav-head-fixed = Fixed
settings-nav-head-fixed-hint = Tracking paused for static speakers
settings-nav-visual-section = Visual
settings-nav-visual = Visual & Stage

## The signal chain card at the bottom of the sidebar.

chain-title = Signal chain
chain-no-output = No audio output
chain-discrete = Discrete
chain-objects-lfe = Objects + LFE
chain-stereo = 2 ch
chain-saf-hrtf = SAF HRTF → HpTF → Stereo Out
chain-room = Room Renderer → HpTF → Stereo Out
chain-speakers-discrete = Discrete channels → System Spatial
chain-speakers = Speaker Panner → System Spatial
chain-windows-discrete = Channels → Windows Spatial Audio
chain-windows = Objects + LFE → Windows Spatial Audio

## The status strip at the bottom of the window.

settings-status-room-pending = Room change pending. Resume playback to apply it.
settings-status-preparing = Preparing audio settings…
settings-status-current = Current output
settings-no-backend = No playback backend available

## Engine pages.

settings-saf-hrtf-subtitle = Free-field binaural convolution directly from a SOFA dataset. Independent of Room Renderer.
settings-room-subtitle = Independent physical listening-room acoustic renderer (direct + early + late). Replaces SAF HRTF.
settings-speakers-title = Speakers / System Spatial
settings-speakers-subtitle = Multi-channel speaker bed handed to the OS spatialiser or multichannel output.
settings-windows-subtitle = Sends objects and discrete channels directly to Windows Spatial Audio without local speaker panning or binaural convolution.
settings-windows-pipeline = Passthrough Pipeline
settings-windows-pipeline-body = When dynamic slots run short, discrete channels use matching static speakers. The entire layout stays fixed and player head tracking pauses until all channels can use dynamic objects again.
settings-windows-configure-head = Configure Head Tracking →
settings-headphones-bypass = Bypass HpTF
settings-headphones-bypass-ab = Bypass HpTF (A/B)
settings-head-paused = Head tracking is paused while discrete channels use static speakers. Your tracking settings are preserved.

## Windows endpoint capabilities (Output & Mode, Windows only).

endpoints-title = Windows endpoint capabilities
endpoints-none = No active render endpoints.
endpoints-checking = Checking audio endpoints…
endpoints-system-default = { $device } · system default
endpoints-max-dynamic = Maximum dynamic objects
endpoints-dynamic-unavailable = Dynamic object capacity unavailable
endpoints-active-format = Active spatial format
endpoints-active-format-unavailable = Active spatial format unavailable · { $error }
endpoints-static-mask = Native static mask
endpoints-static-7-1-4 = 7.1.4 static bed
endpoints-static-8-1-4-4 = 8.1.4.4 static bed
endpoints-supported = Supported
endpoints-not-supported = Not supported
endpoints-static-not-queried = Static speaker capability not queried

## Output & Mode page.

output-title = Output & Render Mode
output-subtitle = Select an engine for playback, or configure the active engine.
output-engine-section = Spatial rendering engine
output-policy-section = Backend Policy
output-playback-mode = Playback mode
output-flow-section = Active Signal Flow
flow-decoder = Decoder
flow-saf-hrtf = SAF HRTF (Free-field)
flow-hptf = Headphone HpTF
flow-stereo-out = Stereo Out
flow-room = Room Renderer (Direct + Early + Late)
flow-discrete = Discrete channels
flow-system-spatialiser = System Spatialiser
flow-speaker-panner = Speaker Panner
flow-windows = Windows Spatial Audio
flow-windows-objects = Windows Spatial Audio (Objects + LFE)
flow-wasapi = WASAPI Endpoint

## Settings search.
settings-search-hint = Search settings
settings-search-none = No setting matches “{ $query }”.
settings-search-section = Section
settings-search-matches = Settings
