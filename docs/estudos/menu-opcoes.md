# Opções dos menus de ezQuake, unezQuake e FTE

Levantamento feito para o menu do QWNext cobrir tudo o que os outros clientes oferecem. O pedido foi: "trazer todas as opções pra abranger tudo que tem lá também e criar aqui, senão vai parecer incompleto".

- **Fontes:**
  - unezQuake `src/menu_options.c` (334 entradas). É igual ao ezQuake, menos "Ruleset", que só o ezQuake tem, e "Smart Spawn", que só o unezQuake tem.
  - FTE `engine/client/m_options.c` (149 entradas).
- **Marcação:** `[x]` = o QWNext já tem algo equivalente (configuração ou comando); `[ ]` = falta.
- **Como usar:** cada seção vira uma página ou grupo de Ajustes, igual nos três temas. Muitas opções dependem de recursos ainda não feitos (HUD novo, multiview, rastros de projétil, bloom); essas entram junto com o recurso.

## unezQuake / ezQuake

### settplayer
- [ ] Advanced Options (`menu_advanced`)

**Player Settings**

- [x] Name (`name`)
- [ ] Teamchat Name (`cl_fakename`)
- [ ] Teamchat Name Suffix (`cl_fakename_suffix`)
- [ ] Gender (`gender`)
- [x] Team (`team`)
- [x] Skin (`skin`)
- [x] Shirt Color (`topcolor`)
- [x] Pants Color (`bottomcolor`)
- [x] Fullbright Skins (`r_fullbright`)

**Weapon Handling**

- [ ] Gun Autoswitch =
- [ ] Gun Preselect (`cl_weaponpreselect`)
- [ ] Gun Auto Hide (`cl_weaponhide`)

**Movement**

- [x] Always Run = (`cl_run`)
- [ ] Smart Jump (`cl_smartjump`)
- [ ] Smart Spawn (`cl_smartspawn`)
- [ ] Movement Scripts (`allow_scripts`)

**Team Skin & Colors**

- [x] Shirt Color (`cl_teamtopcolor`)
- [x] Pants Color (`cl_teambottomcolor`)
- [x] Skin (`cl_teamskin`)
- [ ] Force Skins (`teamforceskins`)
- [ ] Quad Skin (`cl_teamquadskin`)
- [ ] Pent Skin (`cl_teampentskin`)
- [ ] Quad+Pent Skin (`cl_teambothskin`)

**Enemy Skin & Colors**

- [x] Shirt Color (`cl_enemytopcolor`)
- [x] Pants Color (`cl_enemybottomcolor`)
- [x] Skin (`cl_enemyskin`)
- [ ] Force Skins (`enemyforceskins`)
- [ ] Quad Skin (`cl_enemyquadskin`)
- [ ] Pent Skin (`cl_enemypentskin`)
- [ ] Quad+Pent Skin (`cl_enemybothskin`)

### settfps
- [ ] Advanced Options (`menu_advanced`)

**Presets**

- [ ] GFX Preset =

**Field Of View**

- [ ] Draw Distance (`r_farclip`)
- [x] View Size (fov) (`scr_fov`)
- [ ] Screen Size (`scr_viewsize`)
- [ ] Rollangle (`cl_rollangle`)
- [ ] Rollspeed (`cl_rollspeed`)
- [ ] Gun Kick (`v_gunkick`)
- [ ] Kick Pitch (`v_kickpitch`)
- [ ] Kick Roll (`v_kickroll`)
- [ ] Kick Time (`v_kicktime`)
- [ ] View Height (`v_viewheight`)

**Textures**

- [x] Luma (`gl_lumatextures`)
- [ ] Detail (`gl_max_size`)
- [ ] Miptex (`gl_miptex`)
- [ ] No Textures (`gl_textureless`)

**Player & Weapon Model**

- [ ] Powerup Luma (`gl_powerupshells`)
- [ ] Weapon Opacity (`cl_drawgun`)
- [ ] Weapon Size (`r_viewmodelsize`)
- [ ] Weapon Shift (`r_viewmodeloffset`)
- [ ] Weapon Muzzleflashes (`cl_muzzleflash`)
- [ ] Outline (`gl_outline`)

**Environment**

- [x] Fullbright World (`r_fullbright`)
- [ ] Simple Sky (`r_fastsky`)
- [ ] Simple Walls (`r_drawflat`)
- [ ] Simple Turbs (`r_fastturb`)
- [ ] Simple Items (`gl_simpleitems`)
- [ ] Simple Items Orientation (`gl_simpleitems_orientation`)
- [ ] Draw Flame (`r_drawflame`)
- [ ] Backpack Filter (`cl_backpackfilter`)
- [ ] Gib Filter (`cl_gibfilter`)
- [ ] Dead Body Filter (`cl_deadbodyfilter`)

**Projectiles**

- [ ] Explosion Type (`r_explosiontype`)
- [ ] Rocket Model (`cl_rocket2grenade`)
- [ ] Rocket Trail (`r_rockettrail`)
- [ ] Rocket Light (`r_rocketlight`)
- [ ] Grenade Trail (`r_grenadetrail`)
- [ ] Fakeshaft (`cl_fakeshaft`)
- [ ] Hide Nails (`amf_hidenails`)
- [ ] Hide Rockets (`amf_hiderockets`)

**Lighting**

- [ ] GL Bloom (`r_bloom`)
- [ ] Powerup Glow (`r_powerupglow`)
- [ ] Damage Flash (`v_damagecshift`)
- [ ] Pickup Flash (`v_bonusflash`)
- [ ] Colored Lights (`gl_colorlights`)
- [ ] Fast Lights (`gl_flashblend`)
- [x] Dynamic Lights (`r_dynamic`)
- [ ] Darken Map (`gl_lightmode`)
- [ ] Particle Shaft (`amf_lightning`)

### settview
- [ ] Advanced Options (`menu_advanced`)

**Head Up Display**

- [ ] HUD Type (`scr_new`)
- [x] Crosshair (`crosshair`)
- [ ] Crosshair Size (`crosshairsize`)
- [ ] Crosshair Alpha (`crosshairalpha`)
- [x] Overhead Name (`scr_autoid`)

**New HUD**

- [ ] Gameclock (`hud_gameclock_show`)
- [ ] Big Gameclock (`hud_gameclock_big`)
- [ ] Teaminfo Table (`scr_teaminfo`)
- [ ] Own Frags Announcer (`hud_ownfrags_show`)
- [ ] Teamholdbar (`hud_teamholdbar_show`)
- [ ] Teamholdinfo (`hud_teamholdinfo_show`)
- [ ] Clock (`hud_clock_show`)
- [x] FPS (`hud_fps_show`)
- [ ] Radar (`hud_radar_show`)

**Quake Classic HUD**

- [ ] Status Bar (`cl_sbar`)
- [ ] HUD Left (`cl_hudswap`)
- [x] Show FPS (`show_fps`)
- [x] Show Clock (`scr_clock`)
- [ ] Show Gameclock (`scr_gameclock`)

**Tracker Messages**

- [ ] Messages (`amf_tracker_messages`)
- [ ] Flags (`amf_tracker_flags`)
- [ ] Frags (`amf_tracker_frags`)
- [ ] Streaks (`amf_tracker_streaks`)
- [ ] Time (`amf_tracker_time`)
- [ ] Scale (`amf_tracker_scale`)
- [ ] Use Images (`cl_useimagesinfraglog`)
- [ ] Align Right (`amf_tracker_align_right`)

**Message Filtering**

- [ ] Ignore Opponents (`ignore_opponents`)
- [ ] Ignore Spectators (`ignore_spec`)
- [ ] Ignore Qizmo Observers (`ignore_qizmo_spec`)
- [ ] Ignore Flood (`ignore_flood`)
- [ ] Ignore Flood Duration (`ignore_flood_duration`)
- [ ] Message Filtering (`msg_filter`)

**Outgoing Filtering**

- [ ] Filter Colored Text (`cl_sayfilter_coloredtext`)
- [ ] Send #u/#c Versions (`cl_sayfilter_sendboth`)

**Console Options**

- [ ] Timestamps (`con_timestamps`)
- [ ] Chat Mode (`cl_chatmode`)
- [ ] Completion Format (`con_completion_format`)
- [x] Size (`scr_consize`)
- [ ] Speed (`scr_conspeed`)
- [x] Alpha (`scr_conalpha`)
- [ ] Map Preview (`scr_conback`)
- [ ] Fun Chars Mode (`con_funchars_mode`)
- [ ] Colored Text (`scr_colored`)
- [ ] Notify Time (`con_notifytime`)
- [ ] Notify Lines (`_con_notifylines`)
- [ ] Confirm Quit (`cl_confirmquit`)

**Demo & Observing**

- [ ] Chasecam (`cl_chasecam`)

**Demo Playback**

- [x] Multiview (`cl_multiview`)
- [ ] Display HUD (`cl_mvdisplayhud`)
- [ ] HUD Flip (`cl_mvhudflip`)
- [ ] HUD Vertical (`cl_mvhudvertical`)
- [ ] Inset View (`cl_mvinset`)
- [ ] Inset HUD (`cl_mvinsethud`)
- [ ] Inset Cross (`cl_mvinsetcrosshair`)

**Multiview Demos**

- [ ] Toggle Autotrack =
- [ ] Autohud (`mvd_autohud`)
- [ ] Autotrack Type (`mvd_autotrack`)
- [ ] Autotrack Lock Team (`mvd_autotrack_lockteam`)
- [ ] Moreinfo (`mvd_moreinfo`)
- [ ] Status (`mvd_status`)

### settbinds
- [ ] Advanced Options (`menu_advanced`)

**Mouse Settings**

- [ ] Freelook (`freelook`)
- [x] Sensitivity (`sensitivity`)
- [ ] Menu Mouse Sensitivity (`cursor_sensitivity`)
- [ ] Acceleration (`m_accel`)
- [ ] Invert Mouse =
- [ ] X-axis Sensitivity (`m_yaw`)
- [x] Y-axis Sensitivity (`m_pitch`)
- [ ] Raw Mouse Input (`in_raw`)

**Movement**

- [ ] Attack =
- [ ] Jump/Swim up =
- [ ] Move Forward =
- [ ] Move Backward =
- [ ] Strafe Left =
- [ ] Strafe Right =
- [ ] Turn Left =
- [ ] Turn Right =
- [ ] Swim Up =
- [ ] Swim Down =
- [ ] Zoom In/Out =

**Weapons**

- [ ] Previous Weapon =
- [ ] Next Weapon =
- [ ] Axe =
- [ ] Shotgun =
- [ ] Super Shotgun =
- [ ] Nailgun =
- [ ] Super Nailgun =
- [ ] Grenade Launcher =
- [ ] Rocket Launcher =
- [ ] Thunderbolt =

**Chat settings**

- [ ] Chat =
- [ ] Teamchat =

**Miscellaneous**

- [ ] Show Scores =
- [ ] Screenshot =
- [ ] Pause =
- [ ] Quit =
- [ ] Proxy Menu =

**Demo & Spec**

- [ ] Demo Controls =
- [ ] Autotrack =
- [ ] Play =
- [ ] Stop =
- [ ] Pause =
- [ ] Fast Forward =

**Teamplay**

- [ ] Report Status =
- [ ] Lost Location =
- [ ] Location Safe =
- [ ] Point At Item =
- [ ] Took Item =
- [ ] Need Items =
- [ ] Yes/Ok =
- [ ] Coming From Location =
- [ ] Help Location =
- [ ] Get Quad =
- [ ] Get Pent =
- [ ] Enemy Quad Dead =
- [ ] Enemy Has Powerup =
- [ ] Trick At Location =
- [ ] Replace At Location =
- [ ] You Take Item =
- [ ] Waiting =
- [ ] Enemy Slipped =

### settmisc
- [ ] Advanced Options (`menu_advanced`)

**Match Tools**

- [ ] Auto Screenshot (`match_auto_sshot`)
- [ ] Screenshot Format (`scr_sshot_format`)
- [ ] Auto Record Demo (`match_auto_record`)
- [ ] Demo Format (`demo_format`)
- [ ] Auto Log Match (`match_auto_logconsole`)
- [ ] Log Readable (`log_readable`)

**Paths**

- [ ] Media Paths Type (`cl_mediaroot`)
- [ ] Screenshots Path (`scr_sshot_dir`)
- [ ] Demos Path (`demo_dir`)
- [ ] Logs Path (`log_dir`)
- [ ] Qizmo Path (`qizmo_dir`)
- [ ] QWDTools Path (`qwdtools_dir`)
- [ ] Set qw:// assoc. =
- [ ] Linear Interpolation (`cl_nolerp`)
- [ ] In-Game Menu (`menu_ingame`)

### settsystem
- [ ] Advanced Options (`menu_advanced`)

**Video**

- [ ] Gamma (`v_gamma`)
- [ ] Gamma control (`vid_software_palette`)
- [ ] Contrast (`v_contrast`)
- [ ] Lightmap Intensity (`gl_modulate`)
- [ ] Clear Video Buffer (`gl_clear`)
- [ ] Anisotropy Filter (`gl_anisotropy`)
- [ ] Quality Mode (`gl_texturemode`)

**Screen Settings**

- [ ] Use desktop resolution (`vid_usedesktopres`)
- [ ] Resolution =
- [ ] Vertical Sync (`r_swap`)
- [ ] Vsync Lag Fix (`vid_vsync_lag_fix`)
- [ ] Bit Depth =
- [ ] Fullscreen =
- [ ] Apply Changes =

**Renderer**

- [ ] Mode (`vid_renderer`)
- [ ] Apply Changes =

**Framebuffer**

- [ ] Mode (`vid_framebuffer`)
- [ ] HDR (`vid_framebuffer_hdr`)
- [ ] HDR Tonemap (`vid_framebuffer_hdr_tonemap`)
- [x] Scale (`vid_framebuffer_scale`)
- [ ] Multisample (`vid_framebuffer_multisample`)
- [ ] FXAA (`vid_framebuffer_fxaa`)
- [ ] Apply Changes =

**Font**

- [ ] Width (`r_conwidth`)
- [ ] Height (`r_conheight`)

**Sound & Volume**

- [x] Primary Volume (`s_volume`)
- [ ] Mute/Unmute =
- [ ] Self Volume Levels (`cl_chatsound`)
- [ ] Chat Volume (`con_sound_mm1_volume`)
- [ ] Team Chat Volume (`con_sound_mm2_volume`)
- [ ] Spectator Volume (`con_sound_spec_volume`)
- [ ] Other Volume (`con_sound_other_volume`)
- [ ] Static Sounds (`cl_staticsounds`)
- [x] Sounds When Minimized (`sys_inactivesound`)
- [ ] Quality (`s_khz`)
- [ ] Buffer size (`s_desiredsamples`)

**Connection**

- [ ] Bandwidth Limit (`rate`)
- [ ] Early Packets (`cl_earlypackets`)
- [ ] Packetloss (`cl_c2s`)
- [ ] QTV Buffer Adjusting (`qtv_adjustbuffer`)

**Miscellaneous**

- [ ] FPS Limit =
- [ ] Process Priority (`sys_highpriority`)
- [ ] Taskbar Flash (`vid_flashonactivity`)
- [ ] Taskbar Name (`cl_window_caption`)

### settconfig
- [ ] Advanced Options (`menu_advanced`)
- [ ] Go To Console =

**Load & Save**

- [ ] Reload Settings =
- [ ] Save Settings =
- [ ] Save To Profile Dir (`cfg_use_home`)
- [ ] Save To Mod Directory (`cfg_use_gamedir`)
- [ ] Reset To Defaults =

**Export & Import**

- [ ] Load Script =
- [ ] Import config ... =
- [ ] Export config ... =

**Config Saving Options**

- [ ] Reset Saving Options =
- [ ] Auto Save On Quit (`cfg_save_onquit`)
- [ ] Save Unchanged Opt. (`cfg_save_unchanged`)
- [ ] Backup Old File (`cfg_backup`)
- [ ] Load Legacy (`cfg_legacy_exec`)
- [ ] Aliases (`cfg_save_aliases`)
- [ ] Binds (`cfg_save_binds`)
- [ ] Cmdline (`cfg_save_cmdline`)
- [ ] Init Commands (`cfg_save_cmds`)
- [ ] Variables (`cfg_save_cvars`)
- [ ] Userinfo (`cfg_save_userinfo`)

## FTE
- [ ] Auto-save Settings (`cfg_save_auto`)
- [ ] View Projection (`r_projection`)
- [ ] FOV Mode (`scr_fov_mode`)
- [x] Field of View (`scr_fov`)
- [x] Mouse Speed (`sensitivity`)
- [x] Crosshair (`crosshair`)
- [ ] Lookspring (`lookspring`)
- [ ] Lookstrafe (`lookstrafe`)
- [ ] Windowed Mouse (`in_windowed_mouse`)
- [ ] Auto Save (`sv_autosave`)
- [ ] Auto Record (`sv_demo`)
- [ ] Force Protocol (`cl_loopbackprotocol`)
- [ ] QC Debugger (`pr_debugger`)

**Sound Options = true**

- [ ] Output Device (`snd_device`)
- [x] Volume (`volume`)
- [ ] Speaker Setup (`snd_speakers`)
- [ ] Frequency (`snd_khz`)
- [ ] Low Quality (8-bit) (`snd_loadas8bit`)
- [ ] Flip Speakers (`snd_leftisright`)
- [ ] Mixahead (`_snd_mixahead`)
- [ ] Disable All Sounds (`nosound`)
- [ ] Player Sound Volume (`snd_playersoundvolume`)
- [ ] Ambient Volume (`ambient_level`)
- [ ] Ambient Fade (`ambient_fade`)
- [ ] Static Sounds (`cl_staticsounds`)
- [ ] Music Volume (`bgmvolume`)
- [ ] Doppler Factor (`snd_doppler`)
- [ ] Sound While Inactive (`snd_inactive`)

**Voice Options = true**

- [ ] Microphone Device (`snd_voip_capturedevice`)
- [ ] Voice Volume (`snd_voip_play`)
- [ ] Microphone Test (`snd_voip_test`)
- [ ] Microphone Volume (`snd_voip_micamp`)
- [ ] Activation Mode (`snd_voip_send`)
- [ ] Act. Threshhold (`snd_voip_vad_threshhold`)
- [ ] Audio Ducking (`snd_voip_ducking`)
- [ ] Noise Cancelation (`snd_voip_noisefilter`)
- [ ] Codec (`snd_voip_codec`)

**Particle Options = true**

- [ ] Particle System (`r_particlesystem`)
- [ ] Particle Set (`r_particledesc`)
- [ ] Rocket Trail (`r_rockettrail`)
- [ ] Grenade Trail (`r_grenadetrail`)
- [ ] Particle Physics (`r_bouncysparks`)
- [ ] Particle Stains (`r_bloodstains`)
- [ ] Content Switching (`r_part_contentswitch`)
- [ ] Surface Emitting (`r_part_rain`)
- [ ] Surface Quantity (`r_part_rain_quantity`)
- [ ] Model Emitting (`gl_part_flame`)
- [ ] Trace Limit (`r_particle_tracelimit`)

**Please Choose Preset = true**

- [ ] anim snapping (`r_nolerp`)
- [ ] nq physics (`sv_nqplayerphysics`)
- [ ] anim snapping (`r_nolerp`)
- [ ] model swimming (`gl_affinemodels`)
- [ ] rgb lighting (`r_loadlits`)
- [ ] deluxemaps (`r_deluxemapping_cvar`)
- [ ] bloom (`r_bloom`)
- [ ] force rtlights (`r_shadow_realtime_world_importlightentitiesfrommap`)
- [ ] Auto-save Settings (`cfg_save_auto`)

**FPS Options = true**

- [ ] Apply
- [x] Show FPS (`show_fps`)
- [x] Framerate Limiter (`cl_maxfps`)
- [ ] Yield CPU (`cl_yieldcpu`)
- [ ] Half-Rate Shading (`r_halfrate`)
- [ ] Player lerping (`cl_lerp_players`)
- [ ] Entity lerping (`cl_nolerp`)
- [ ] Content Blend (`v_contentblend`)
- [ ] Gib Filter (`cl_gibfilter`)
- [ ] Dead Body Filter (`cl_deadbodyfilter`)
- [ ] Explosion Sprite (`cl_expsprite`)
- [ ] Rockets to Grenades (`cl_r2g`)
- [ ] Skybox

**Rendering Options = true**

- [ ] Graphics (`r_graphics`)
- [ ] Disable VIS (`r_novis`)
- [ ] Fast Sky (`r_fastsky`)
- [ ] Lerp Images (`gl_lerpimages`)
- [ ] Disable Model Lerp (`r_nolerp`)
- [ ] Disable Framegroup Lerp (`r_noframegrouplerp`)
- [ ] Model Bobbing (`cl_item_bobbing`)
- [ ] Scene Cache (`r_temporalscenecache`)
- [ ] Water Warp (`r_waterwarp`)
- [ ] Water Alpha (`r_wateralpha`)
- [x] Viewmodel Alpha (`r_drawviewmodel`)
- [ ] Screen Tints (`gl_cshiftenabled`)
- [ ] Ignore Player Colors (`gl_nocolors`)
- [ ] Log Centerprints (`scr_logcenterprint`)
- [ ] FXAA (`r_fxaa`)
- [ ] Bloom (`r_bloom`)
- [ ] HDR (`r_hdr_irisadaptation`)

**Texture Options = true**

- [ ] Load Replacements (`gl_load24bit`)
- [ ] Simple Texturing (`r_drawflat`)
- [ ] 3D Filter Mode (`gl_texturemode`)
- [ ] 2D Filter Mode (`gl_texturemode2d`)
- [ ] Anisotropy (`gl_texture_anisotropic_filtering`)
- [ ] Software-style Rendering (`r_softwarebanding_cvar`)
- [ ] Specular Highlights (`gl_specular`)
- [ ] Detail Textures (`gl_detail`)
- [ ] offsetmapping (`r_glsl_offsetmapping`)
- [ ] Texture Compression (`gl_compress`)
- [ ] 3D Picmip (`gl_picmip`)
- [ ] 2D Picmip (`gl_picmip2d`)
- [ ] World Mipcap (`gl_mipcap`)
- [ ] Max Texture Size (`gl_max_size`)

**Lighting Options = true**

- [ ] Raytrace Shadows (`r_shadow_raytrace`)
- [ ] Soft Shadows (`r_shadow_shadowmapping`)
- [ ] Apply Lighting
- [ ] Lightmap Format (`r_lightmap_format`)
- [ ] LIT Loading (`r_loadlits`)
- [ ] Deluxemapping (`r_deluxemapping_cvar`)
- [ ] Lightstyle Lerp (`r_lightstylesmooth`)
- [ ] Flash Blend (`r_flashblend`)
- [ ] Explosion Light (`r_explosionlight`)
- [ ] Rocket Light (`r_rocketlight`)
- [ ] Powerup Glow (`r_powerupglow`)
- [ ] Powerup Shell (`v_powerupshell`)
- [ ] Blob Shadows (`r_shadows`)
- [ ] Stains (`r_stains`)
- [ ] No Light Direction (`r_nolightdir`)
- [ ] Model Fullbrights (`r_fb_models`)

**Video Options = true**

- [ ] Apply Settings
- [ ] Renderer (`vid_renderer`)
- [ ] Orientation (`sys_orientation`)
- [ ] Display Mode (`vid_fullscreen`)
- [ ] MSAA (`vid_multisample`)
- [ ] Color Depth (`vid_bpp`)
- [ ] Refresh Rate (`vid_refreshrate`)
- [ ] Width
- [ ] Height
- [ ] Color Depth
- [ ] Refresh Rate
- [ ] Amount (`vid_conautoscale`)
- [ ] Width
- [ ] Height
- [ ] sRGB (`vid_srgb`)
- [ ] Gamma Mode (`vid_hardwaregamma`)
- [ ] Gamma (`v_gamma`)
- [ ] Contrast (`v_contrast`)
- [ ] Brightness (`v_brightness`)
- [ ] View Size (`scr_viewsize`)
- [x] VSync (`vid_vsync`)
- [x] Framerate Limiter (`cl_maxfps`)
- [ ] Yield CPU (`cl_yieldcpu`)

## Referência: SoftWorld (dsvensson/softworld)

Cliente QuakeWorld com renderizador por software, com menu em MenuQC (`menu-qc/`) e licença GPL v2. Serve só de referência de funções; não copiar código.

- [x] Jogadores de cada servidor na lista (`sb_players`)
- [ ] Partidas do hub.quakeworld.nu com filtros (`hub.qc`); precisa de cliente HTTPS (WinHTTP no Windows, libcurl no Linux)
- [ ] Fontes editáveis no navegador: lista de masters e servidores adicionados à mão (`sb_sources`)
- [ ] Atalhos de teclado no navegador: entrar, assistir, copiar endereço
