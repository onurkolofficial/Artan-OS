//! Display, Sound, Input, Power & Storage settings page builders.

use super::*;

impl SettingsWindow {
    pub(super) fn build_devices_page(&self, page: usize, blocks_out: &mut Vec<Block>, x: i32, w: i32, y_out: &mut i32) {
        let mut blocks = core::mem::take(blocks_out);
        let mut y = *y_out;
        match page {
            PAGE_DISPLAY => {
                if self.sub_screen == SubScreen::DisplayHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.display.hw_sub",
                            "Active display output, GPU controller and supported resolutions",
                        )),
                    );
                    let lines = self.display_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.display.current", "Current Display Output"),
                        icon: IconId::Display,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let mut gpu_lines = self.hw_tabs.get(2).cloned().unwrap_or_default();
                    if gpu_lines.is_empty() {
                        gpu_lines.push(self.display_info.clone());
                    }
                    let gh = 38 + gpu_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, gh),
                        title: self.loc.tr("settings.about.hw_gpu_card", "Display, GPU & Input"),
                        icon: IconId::Gpu,
                        lines: gpu_lines,
                    });
                    y += gh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.display.section", "Display & Modesetting"),
                        Some(self.loc.tr(
                            "settings.display.subtitle",
                            "Monitor-aware resolution, multi-monitor layout and visual comfort",
                        )),
                    );

                    // 1.1 & 1.2: Monitor-aware Resolution SelectBox + Auto-Detect button
                    let res_h = 72;
                    let res_rect = Rect::new(x, y, w, res_h);
                    let detect_w = 132;
                    let sel_w = 196;
                    let detect_rect = Rect::new(
                        res_rect.right() - 14 - detect_w,
                        res_rect.y + (res_h - 36) / 2,
                        detect_w,
                        36,
                    );
                    let select_rect = Rect::new(
                        detect_rect.x - 10 - sel_w,
                        res_rect.y + (res_h - 38) / 2,
                        sel_w,
                        38,
                    );
                    blocks.push(Block::ResSelect {
                        rect: res_rect,
                        select_rect,
                        detect_rect,
                        title: self.loc.tr("settings.display.resolution", "Display Resolution"),
                        desc: format!(
                            "{}: {}",
                            self.loc.tr("settings.display.native_lbl", "Monitor native"),
                            self.disp_native
                        ),
                        icon: IconId::Display,
                    });
                    y += res_h + BLOCK_GAP;

                    let cur_scale = self
                        .get("display_scale")
                        .trim()
                        .parse::<u16>()
                        .unwrap_or(100);
                    let scale_idx = match cur_scale {
                        125 => 1,
                        150 => 2,
                        175 => 3,
                        200 => 4,
                        _ => 0,
                    };
                    let dpi = (96u32 * (cur_scale as u32)) / 100;
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_DISP_SCALE,
                        self.loc.tr("settings.display.scale", "Display Scaling"),
                        format!(
                            "{} ({}% · {} DPI)",
                            self.loc.tr(
                                "settings.display.scale_desc",
                                "Scale interface, text, and icons for your screen DPI"
                            ),
                            cur_scale,
                            dpi
                        ),
                        IconId::IconSize,
                        vec![
                            String::from("100%"),
                            String::from("125%"),
                            String::from("150%"),
                            String::from("175%"),
                            String::from("200%"),
                        ],
                        Some(scale_idx),
                        vec![
                            PageAction::Command(String::from("display scale 100")),
                            PageAction::Command(String::from("display scale 125")),
                            PageAction::Command(String::from("display scale 150")),
                            PageAction::Command(String::from("display scale 175")),
                            PageAction::Command(String::from("display scale 200")),
                        ],
                    );

                    // 1.3: Multi-Monitor Arrangement, Extend & Mirror
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.display.multi_section", "Multiple Displays & Arrangement"),
                        Some(self.loc.tr(
                            "settings.display.multi_subtitle",
                            "Drag monitors left or right to arrange, or switch between Extend and Mirror",
                        )),
                    );

                    blocks.push(Block::MonitorArrange {
                        rect: Rect::new(x, y, w, 152),
                    });
                    y += 152 + BLOCK_GAP;

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_DISP_SECOND_TOG,
                        self.loc.tr("settings.display.second_mon", "Second Display (External / Virtual)"),
                        self.loc.tr(
                            "settings.display.second_mon_desc",
                            "Enable a secondary display output for Extend or Mirror mode",
                        ),
                        IconId::Display,
                        self.disp_second,
                        PageAction::Command(String::from("display second toggle")),
                    );

                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_DISP_LAYOUT,
                        self.loc.tr("settings.display.layout_mode", "Display Projection Mode"),
                        self.loc.tr(
                            "settings.display.layout_mode_desc",
                            "Choose Single Display, Extend across monitors, or Mirror (Duplicate)",
                        ),
                        IconId::Display,
                        vec![
                            self.loc.tr("settings.display.mode_single", "Single"),
                            self.loc.tr("settings.display.mode_extend", "Extend"),
                            self.loc.tr("settings.display.mode_mirror", "Mirror"),
                        ],
                        Some(self.disp_layout as usize),
                        vec![
                            PageAction::Command(String::from("display layout single")),
                            PageAction::Command(String::from("display layout extend")),
                            PageAction::Command(String::from("display layout mirror")),
                        ],
                    );

                    let night = self.night_light_on();
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_NIGHT_TOG,
                        self.loc.tr(
                            "settings.display.night_light",
                            "Night Light (Warm Eye Comfort)",
                        ),
                        self.loc.tr(
                            "settings.display.night_light_desc",
                            "Warm the display color temperature for comfortable viewing",
                        ),
                        IconId::Sun,
                        night,
                        PageAction::Command(String::from("display night toggle")),
                    );

                    let bright_cur = self
                        .hw_tabs
                        .get(2)
                        .and_then(|lines| {
                            lines.iter().find_map(|l| {
                                let p = l.find("Brightness:")?;
                                l[p + 11..]
                                    .trim()
                                    .trim_end_matches('%')
                                    .split_whitespace()
                                    .next()
                                    .and_then(|n| n.parse::<i32>().ok())
                            })
                        })
                        .unwrap_or(self.get_i32("brightness", 100))
                        .clamp(40, 100);
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_BRIGHT,
                        self.loc.tr("settings.display.brightness", "Brightness"),
                        self.loc.tr(
                            "settings.display.brightness_desc",
                            "Drag to adjust display backlight brightness",
                        ),
                        IconId::Sun,
                        bright_cur,
                        40,
                        100,
                        "%",
                        "display bright",
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_DISP_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.display.hw_desc",
                            "Monitor resolution, GPU adapter and modesetting details",
                        ),
                        badge: self.disp_mon1_res.clone(),
                        icon: IconId::Cpu,
                        sub: SubScreen::DisplayHardware,
                    });
                }
            }
            PAGE_SOUND => {
                if self.sub_screen == SubScreen::SoundHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.sound.hw_sub",
                            "Audio output controller, codec and DMA driver telemetry",
                        )),
                    );
                    let mut aud_lines = vec![self.audio_info.clone()];
                    if let Some(tab) = self.hw_tabs.get(1) {
                        for line in tab {
                            let low = line.to_ascii_lowercase();
                            if low.contains("audio")
                                || low.contains("hda")
                                || low.contains("ac97")
                                || low.contains("codec")
                                || low.contains("microphone")
                                || low.contains("headphone")
                                || low.contains("mic")
                            {
                                aud_lines.push(line.clone());
                            }
                        }
                    }
                    let ah = 38 + aud_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, ah),
                        title: self.loc.tr("settings.audio.section", "Audio Output"),
                        icon: IconId::Audio,
                        lines: compact_str(&aud_lines, 10),
                    });
                    y += ah + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.section", "Audio Output"),
                        Some(self.loc.tr(
                            "settings.audio.subtitle",
                            "Hardware DMA audio output, volume and test tone",
                        )),
                    );
                    blocks.push(Block::Meter {
                        rect: Rect::new(x, y, w, 78),
                        title: self.loc.tr("settings.audio.volume", "Output Volume"),
                        desc: self.audio_info.clone(),
                        icon: if self.audio_muted {
                            IconId::AudioMuted
                        } else {
                            IconId::Audio
                        },
                        value: if self.audio_muted { 0 } else { self.audio_vol },
                        danger: self.audio_muted,
                    });
                    y += 78 + BLOCK_GAP;

                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_VOLUME,
                        self.loc.tr("settings.audio.volume_slider", "Master Volume"),
                        self.loc.tr("settings.audio.controls_desc", "Drag to set output volume level"),
                        IconId::Audio,
                        if self.audio_muted { 0 } else { self.audio_vol as i32 },
                        0,
                        100,
                        "%",
                        "audio volume",
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_AUD_MUTE_TOG,
                        self.loc.tr("settings.audio.mute_toggle", "Mute Audio Output"),
                        self.loc.tr(
                            "settings.audio.mute_toggle_desc",
                            "Silence hardware DMA PCM output without changing master volume",
                        ),
                        IconId::AudioMuted,
                        self.audio_muted,
                        PageAction::Command(String::from(if self.audio_muted {
                            "audio mute off"
                        } else {
                            "audio mute on"
                        })),
                    );

                    let cur_out = self.get("audio_output");
                    let hp_plugged = self.get("audio_hp_plugged") == "true";
                    let mic_present = self.get("mic_present") == "true";
                    let mic_muted = self.get("mic_muted") == "true";
                    let mic_vol = self.get_i32("mic_vol", 85).clamp(0, 100);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.output_device", "Output Device"),
                        Some(self.loc.tr(
                            "settings.audio.output_device_desc",
                            "Automatic jack sensing or manual Speakers / Headphones selection",
                        )),
                    );
                    let hp_badge = if hp_plugged {
                        self.loc.tr("settings.audio.plugged", "Plugged")
                    } else {
                        String::new()
                    };
                    push_option_list(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        vec![
                            ListEntry {
                                id: ID_LIST_AUD_OUT,
                                title: self.loc.tr("settings.audio.out_auto", "Automatic (Jack Sense)"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_auto_desc",
                                    "Switches automatically when headphones are connected",
                                ),
                                badge: String::new(),
                                icon: Some(IconId::Audio),
                                selected: cur_out != "speakers" && cur_out != "headphones",
                                action: PageAction::Command(String::from("audio output auto")),
                            },
                            ListEntry {
                                id: ID_LIST_AUD_OUT + 1,
                                title: self.loc.tr("settings.audio.out_spk", "Built-in Speakers"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_spk_desc",
                                    "Route stereo PCM output to system speakers",
                                ),
                                badge: String::new(),
                                icon: Some(IconId::Speaker),
                                selected: cur_out == "speakers",
                                action: PageAction::Command(String::from("audio output speakers")),
                            },
                            ListEntry {
                                id: ID_LIST_AUD_OUT + 2,
                                title: self.loc.tr("settings.audio.out_hp", "Headphones"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_hp_desc",
                                    "Route stereo PCM output to headphone jack",
                                ),
                                badge: hp_badge,
                                icon: Some(IconId::Headphones),
                                selected: cur_out == "headphones",
                                action: PageAction::Command(String::from("audio output headphones")),
                            },
                        ],
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.mic_section", "Microphone Input"),
                        Some(if mic_present {
                            self.loc.tr("settings.audio.mic_ready", "Intel HDA Microphone detected")
                        } else {
                            self.loc.tr("settings.audio.mic_soft", "Audio input capture ready")
                        }),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_MIC_MUTE_TOG,
                        self.loc.tr("settings.audio.mic_enable", "Enable Microphone"),
                        self.loc.tr(
                            "settings.audio.mic_enable_desc",
                            "Allow applications and voice recorder to capture microphone audio",
                        ),
                        if mic_muted { IconId::MicOff } else { IconId::Mic },
                        !mic_muted,
                        PageAction::Command(String::from(if mic_muted {
                            "audio mic on"
                        } else {
                            "audio mic off"
                        })),
                    );
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_MIC,
                        self.loc.tr("settings.audio.mic_gain", "Microphone Input Level"),
                        self.loc.tr("settings.audio.mic_gain_desc", "Adjust microphone capture gain"),
                        IconId::Mic,
                        if mic_muted { 0 } else { mic_vol },
                        0,
                        100,
                        "%",
                        "audio mic vol",
                    );

                    if !self.mixer_channels.is_empty() {
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.audio.mixer_section", "Application Volume Mixer"),
                            Some(self.loc.tr(
                                "settings.audio.mixer_desc",
                                "Per-application software PCM mixer volume levels",
                            )),
                        );
                        for (idx, (cid, cname, cvol, cmuted, cact)) in
                            self.mixer_channels.iter().take(6).enumerate()
                        {
                            let cdesc = if *cact {
                                self.loc.tr("settings.audio.stream_active", "Playing audio stream")
                            } else {
                                self.loc.tr("settings.audio.stream_idle", "Ready")
                            };
                            let prefix = format!("audio appvol {}", cid);
                            push_slider(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_MIXER_SLIDER_BASE + idx as WidgetId,
                                cname.clone(),
                                cdesc,
                                if *cmuted { IconId::AudioMuted } else { IconId::Audio },
                                if *cmuted { 0 } else { *cvol as i32 },
                                0,
                                100,
                                "%",
                                &prefix,
                            );
                        }
                    }

                    let dnd = self.get("dnd") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_AUD_DND_TOG,
                        self.loc.tr("settings.quick.dnd", "Do Not Disturb"),
                        self.loc.tr(
                            "settings.quick.dnd_desc",
                            "Silence incoming desktop notifications and chime alerts",
                        ),
                        IconId::Moon,
                        dnd,
                        PageAction::Command(String::from(if dnd {
                            "notify dnd off"
                        } else {
                            "notify dnd on"
                        })),
                    );

                    let rect = Rect::new(x, y, w, CHOICE_H);
                    let labels = vec![
                        self.loc.tr("settings.audio.chime", "Artan Chime"),
                        self.loc.tr("settings.audio.bell", "Bell 660 Hz"),
                        self.loc.tr("settings.audio.bass", "Bass 220 Hz"),
                    ];
                    let selected = vec![false; 3];
                    let variants = vec![
                        ButtonVariant::Primary,
                        ButtonVariant::Standard,
                        ButtonVariant::Standard,
                    ];
                    let ids = [ID_AUD_CHIME, ID_AUD_BELL, ID_AUD_BASS];
                    let actions = vec![
                        PageAction::AudioChime,
                        PageAction::AudioTone(660, 160),
                        PageAction::AudioTone(220, 220),
                    ];
                    let opts = choice_option_rects(
                        rect,
                        labels.len(),
                        &labels,
                        &selected,
                        &variants,
                        actions,
                        &ids,
                    );
                    push_choice(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.test_suite", "Hardware Audio Test Suite"),
                        self.loc.tr(
                            "settings.audio.test_suite_desc",
                            "Verify Intel HDA / AC'97 DMA output using synthesized test tones",
                        ),
                        IconId::Audio,
                        opts,
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    let aud_badge = if self.audio_muted {
                        self.loc.tr("osd.muted", "Muted")
                    } else {
                        format!("{}%", self.audio_vol)
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_SOUND_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.sound.hw_desc",
                            "Intel HDA / AC'97 DMA audio controller and driver details",
                        ),
                        badge: aud_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::SoundHardware,
                    });
                }
            }
            PAGE_MOUSE => {
                let mspeed = self.get_i32("mouse_speed", 100).clamp(50, 200);
                if self.sub_screen == SubScreen::MouseHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.mouse.hw_sub",
                            "Connected mouse, touchpad and USB HID input information",
                        )),
                    );
                    let lines = self.input_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.mouse.devices", "Detected Input Devices"),
                        icon: IconId::Mouse,
                        lines,
                    });
                    y += h + BLOCK_GAP;
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.mouse.refresh_desc",
                            "Re-scan PS/2 and USB HID pointer devices",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.mouse.section", "Pointer & Touchpad"),
                        Some(self.loc.tr(
                            "settings.mouse.subtitle",
                            "Adjust pointer sensitivity, button layout, and scroll direction",
                        )),
                    );

                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_MOUSE,
                        self.loc.tr("settings.mouse.speed", "Pointer Speed"),
                        self.loc.tr(
                            "settings.mouse.speed_desc",
                            "Adjust PS/2 and USB HID cursor sensitivity (50% - 200%)",
                        ),
                        IconId::Mouse,
                        mspeed,
                        50,
                        200,
                        "%",
                        "mouse speed",
                    );

                    let left_hand = self.get("mouse_left") == "true";
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_MOUSE_BTN,
                        self.loc.tr("settings.mouse.primary_btn", "Primary Mouse Button"),
                        self.loc.tr(
                            "settings.mouse.primary_btn_desc",
                            "Swap primary and secondary click buttons for left-handed comfort",
                        ),
                        IconId::Mouse,
                        vec![
                            self.loc.tr("settings.mouse.btn_left", "Left (Standard)"),
                            self.loc.tr("settings.mouse.btn_right", "Right (Left-Handed)"),
                        ],
                        Some(if left_hand { 1 } else { 0 }),
                        vec![
                            PageAction::Command(String::from("mouse button left")),
                            PageAction::Command(String::from("mouse button right")),
                        ],
                    );

                    let nat = self.get("mouse_natural") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_MOUSE_NAT_TOG,
                        self.loc.tr("settings.mouse.natural_scroll", "Natural Scrolling"),
                        self.loc.tr(
                            "settings.mouse.natural_scroll_desc",
                            "Reverse vertical scroll wheel direction to follow content movement",
                        ),
                        IconId::Mouse,
                        nat,
                        PageAction::Command(String::from(if nat {
                            "mouse natural off"
                        } else {
                            "mouse natural on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_MOUSE_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.mouse.hw_desc",
                            "Detected PS/2 and USB HID pointer device details",
                        ),
                        badge: format!("{}%", mspeed),
                        icon: IconId::Cpu,
                        sub: SubScreen::MouseHardware,
                    });
                }
            }
            PAGE_POWER => {
                let bat_pct = self.get_i32("battery_pct", 100).clamp(0, 100) as u8;
                if self.sub_screen == SubScreen::PowerHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.power.hw_sub",
                            "Battery charge state, AC adapter and kernel power telemetry",
                        )),
                    );
                    let lines = self.power_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.power.telemetry", "Battery & Power Telemetry"),
                        icon: IconId::Battery,
                        lines,
                    });
                    y += h + BLOCK_GAP;
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.power.refresh_desc",
                            "Re-read battery percentage and power profile telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.power.section", "Power & Battery"),
                        Some(self.loc.tr(
                            "settings.power.subtitle",
                            "Battery telemetry, power profiles and saver mode",
                        )),
                    );

                    let bat_ac = self.get("battery_ac") != "false";
                    let bat_desc = if bat_ac {
                        self.loc.tr("settings.power.ac_plugged", "Plugged in (AC Power Adapter)")
                    } else {
                        self.loc.tr("settings.power.on_battery", "Running on Battery Power")
                    };
                    blocks.push(Block::Meter {
                        rect: Rect::new(x, y, w, 78),
                        title: self.loc.tr("settings.power.charge", "Battery Charge"),
                        desc: bat_desc,
                        icon: IconId::Battery,
                        value: bat_pct,
                        danger: !bat_ac && bat_pct <= 20,
                    });
                    y += 78 + BLOCK_GAP;

                    let saver = self.get("power_saver") == "true";
                    let cur_profile = self.get("power_profile");
                    let p_sel = if cur_profile == "performance" {
                        0
                    } else if cur_profile == "powersaver" || cur_profile == "power_saver" || saver {
                        2
                    } else {
                        1
                    };
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.power.profile", "Power Profile"),
                        Some(self.loc.tr(
                            "settings.power.profile_desc",
                            "Choose how the kernel balances performance and efficiency",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let pwr_entries = vec![
                        ListEntry {
                            id: ID_LIST_PWR_PROF,
                            title: self.loc.tr("settings.power.profile_performance", "Performance"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_perf_desc",
                                "Maximum processor responsiveness and full visual effects",
                            ),
                            badge: if p_sel == 0 { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Rocket),
                            selected: p_sel == 0,
                            action: PageAction::Command(String::from("power performance")),
                        },
                        ListEntry {
                            id: ID_LIST_PWR_PROF + 1,
                            title: self.loc.tr("settings.power.profile_balanced", "Balanced"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_bal_desc",
                                "Balanced speed and battery efficiency for daily use",
                            ),
                            badge: if p_sel == 1 { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Cpu),
                            selected: p_sel == 1,
                            action: PageAction::Command(String::from("power balanced")),
                        },
                        ListEntry {
                            id: ID_LIST_PWR_PROF + 2,
                            title: self.loc.tr("settings.power.profile_saver", "Power Saver"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_saver_desc",
                                "Saves power by pausing blur, transparency and shadows",
                            ),
                            badge: if p_sel == 2 { act_badge } else { String::new() },
                            icon: Some(IconId::Battery),
                            selected: p_sel == 2,
                            action: PageAction::Command(String::from("power powersaver")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, pwr_entries);

                    let toggle_cmd = if saver {
                        String::from("power balanced")
                    } else {
                        String::from("power powersaver")
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_POWER_SAVER_TOG,
                        self.loc.tr(
                            "settings.fx.power_saver",
                            "Power Saver (Disable Blur, Transparency & Shadows)",
                        ),
                        self.loc.tr(
                            "settings.power.saver_desc",
                            "Pause blur, transparency and shadows to reduce power usage",
                        ),
                        IconId::Battery,
                        saver,
                        PageAction::Command(toggle_cmd),
                    );

                    let show_bat_pct = self.get("panel_show_battery_pct") != "false";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_POWER_BAT_PCT_TOG,
                        self.loc.tr("settings.panel.show_bat_pct", "Show Battery Percentage"),
                        self.loc.tr(
                            "settings.panel.show_bat_pct_desc",
                            "Display the battery charge percentage in the panel status capsule",
                        ),
                        IconId::Battery,
                        show_bat_pct,
                        PageAction::Command(String::from(if show_bat_pct {
                            "panel battery off"
                        } else {
                            "panel battery on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_POWER_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.power.hw_desc",
                            "Battery health, ACPI power source and processor telemetry",
                        ),
                        badge: format!("{}%", bat_pct),
                        icon: IconId::Cpu,
                        sub: SubScreen::PowerHardware,
                    });
                }
            }
            PAGE_STORAGE => {
                if self.sub_screen == SubScreen::StorageHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.storage.hw_sub",
                            "Block devices, AFS/FAT32 mount points and storage controllers",
                        )),
                    );
                    let mut lines = self.storage_info_lines();
                    if !self.mount_lines.is_empty() {
                        for ml in self.mount_lines.iter().take(6) {
                            lines.push(ml.clone());
                        }
                    }
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.storage.devices", "Disks & Mounted Volumes"),
                        icon: IconId::Disk,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.storage.refresh_desc",
                            "Re-enumerate AHCI, NVMe, storage volumes and USB controllers",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else if self.sub_screen == SubScreen::StorageMaintenance {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint", "Storage Maintenance"),
                        Some(self.loc.tr(
                            "settings.storage.maint_sub",
                            "Cleanup, cache synchronization, filesystem checks and file browsing",
                        )),
                    );

                    // Category 1: Cleanup & Trash
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_clean", "Cleanup & Trash"),
                        None,
                    );
                    let trash_desc = format!(
                        "{} {} ({})",
                        self.trash_items,
                        self.loc.tr("settings.storage.trash_items", "item(s) in Trash"),
                        format_bytes_human(self.trash_bytes)
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_TRASH,
                        self.loc.tr("settings.storage.trash_title", "User Trash Cleanup"),
                        trash_desc,
                        IconId::Trash,
                        self.loc.tr("settings.storage.empty_trash", "Empty Trash"),
                        if self.trash_items > 0 {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Subtle
                        },
                        PageAction::EmptyTrash,
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_CLEAR_TEMP,
                        self.loc.tr("settings.storage.clear_temp_title", "Temporary Files Cleanup"),
                        self.loc.tr(
                            "settings.storage.clear_temp_desc",
                            "Remove scratch and temporary files stored in /Data/Temp",
                        ),
                        IconId::Trash,
                        self.loc.tr("settings.storage.clear_temp_btn", "Clear Temp"),
                        ButtonVariant::Standard,
                        PageAction::ClearTempFiles,
                    );

                    // Category 2: Disk Integrity & Cache
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_health", "Disk Integrity & Cache"),
                        None,
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_SYNC,
                        self.loc.tr("settings.storage.sync_title", "Flush Disk Buffers"),
                        self.loc.tr(
                            "settings.storage.sync_desc",
                            "Commit pending AFS journal transactions and dirty disk blocks",
                        ),
                        IconId::Disk,
                        self.loc.tr("settings.storage.sync_btn", "Flush Cache"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("sync")),
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_FSCK,
                        self.loc.tr("settings.storage.fsck_title", "Filesystem Health Check"),
                        self.loc.tr(
                            "settings.storage.fsck_desc",
                            "Audit AFS superblocks, bitmaps and directory metadata consistency",
                        ),
                        IconId::CheckCircle,
                        self.loc.tr("settings.storage.fsck_btn", "Verify FS (fsck)"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("fsck")),
                    );

                    // Category 3: File Exploration & Analysis
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_files", "File Exploration"),
                        None,
                    );
                    let sel_mp = self
                        .selected_storage_volume()
                        .map(|v| v.mount_point.clone())
                        .unwrap_or_else(|| String::from("/"));
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_OPEN_FM,
                        self.loc.tr("settings.storage.open_fm_title", "Browse Selected Drive"),
                        format!(
                            "{} ({})",
                            self.loc.tr("settings.storage.open_fm_desc", "Open drive in File Manager"),
                            sel_mp
                        ),
                        IconId::FileManager,
                        self.loc.tr("settings.storage.open_fm", "File Manager"),
                        ButtonVariant::Primary,
                        PageAction::Command(String::from("open files")),
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_RESCAN,
                        self.loc.tr("settings.storage.rescan_title", "Rescan Storage Breakdown"),
                        self.loc.tr(
                            "settings.storage.rescan_desc",
                            "Recalculate per-category disk usage for the active volume",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.storage.rescan_btn", "Rescan"),
                        ButtonVariant::Standard,
                        PageAction::RescanStorage,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.section", "Storage & Volumes"),
                        Some(self.loc.tr(
                            "settings.storage.subtitle",
                            "Inspect mounted drives, visual usage breakdown and disk maintenance",
                        )),
                    );

                    // 1. Mounted Storage Drive SelectBox + Rescan button
                    let drive_row_h = 68;
                    let drive_rect = Rect::new(x, y, w, drive_row_h);
                    let rescan_w = 104;
                    let sel_w = (w * 40 / 100).clamp(180, 290);
                    let rescan_rect = Rect::new(
                        drive_rect.right() - 12 - rescan_w,
                        drive_rect.y + (drive_row_h - 32) / 2,
                        rescan_w,
                        32,
                    );
                    let select_rect = Rect::new(
                        rescan_rect.x - 8 - sel_w,
                        drive_rect.y + (drive_row_h - 32) / 2,
                        sel_w,
                        32,
                    );
                    let vol_desc = if let Some(v) = self.selected_storage_volume() {
                        format!(
                            "{} · {} · {}",
                            v.mount_point,
                            v.source,
                            if v.writable { "R/W" } else { "R/O" }
                        )
                    } else {
                        self.loc.tr("settings.storage.drive_desc", "Select a mounted storage volume")
                    };
                    blocks.push(Block::StorageDriveSelect {
                        rect: drive_rect,
                        select_rect,
                        rescan_rect,
                        title: self.loc.tr("settings.storage.drive_title", "Storage Drive"),
                        desc: vol_desc,
                        icon: IconId::Disk,
                    });
                    y += drive_row_h + BLOCK_GAP;

                    // 2. Color-coded Stacked Capacity Bar Chart Card (+ live Spinner while scanning)
                    let chart_h = 128;
                    blocks.push(Block::StorageChart {
                        rect: Rect::new(x, y, w, chart_h),
                    });
                    y += chart_h + BLOCK_GAP;

                    // 3. Per-Category Breakdown Rows (sorted by size desc, keeping all categories visible)
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.cat_section", "Usage by File Type"),
                        Some(self.loc.tr(
                            "settings.storage.cat_sub",
                            "Live breakdown across applications, system, media, documents and temporary files",
                        )),
                    );

                    let cap_bytes = self
                        .selected_storage_volume()
                        .map(|v| v.total_bytes)
                        .unwrap_or(0)
                        .max(self.storage_scan.total_scanned_bytes)
                        .max(1);
                    let files_word = self.loc.tr("settings.storage.files_word", "files");
                    let cat_defs: [(usize, &str, &str, Color, IconId, PageAction); STOR_CAT_COUNT] = [
                        (
                            STOR_CAT_APPS,
                            "settings.storage.cat.apps",
                            "Applications",
                            Color::rgb(56, 189, 248),
                            IconId::Package,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_SYSTEM,
                            "settings.storage.cat.system",
                            "System & Drivers",
                            Color::rgb(129, 140, 248),
                            IconId::Cpu,
                            PageAction::OpenSubScreen(SubScreen::StorageHardware),
                        ),
                        (
                            STOR_CAT_IMAGES,
                            "settings.storage.cat.images",
                            "Images",
                            Color::rgb(52, 211, 153),
                            IconId::FileImage,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_VIDEOS,
                            "settings.storage.cat.videos",
                            "Videos",
                            Color::rgb(192, 132, 252),
                            IconId::FileVideo,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_AUDIO,
                            "settings.storage.cat.audio",
                            "Audio",
                            Color::rgb(244, 114, 182),
                            IconId::Audio,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_DOCS,
                            "settings.storage.cat.docs",
                            "Documents",
                            Color::rgb(251, 191, 36),
                            IconId::FileDoc,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_ARCHIVES,
                            "settings.storage.cat.archives",
                            "Archives",
                            Color::rgb(251, 146, 60),
                            IconId::Folder,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_TEMP,
                            "settings.storage.cat.temp",
                            "Temporary & Trash",
                            Color::rgb(248, 113, 113),
                            IconId::Trash,
                            PageAction::OpenSubScreen(SubScreen::StorageMaintenance),
                        ),
                        (
                            STOR_CAT_OTHER,
                            "settings.storage.cat.other",
                            "Other Files",
                            Color::rgb(148, 163, 184),
                            IconId::FileBinary,
                            PageAction::Command(String::from("open files")),
                        ),
                    ];
                    let mut order: Vec<usize> = (0..STOR_CAT_COUNT).collect();
                    order.sort_by(|&a, &b| {
                        self.storage_scan.cat_bytes[b].cmp(&self.storage_scan.cat_bytes[a])
                    });
                    let cat_row_h = 56;
                    for idx in order {
                        let (cid, tkey, tdef, color, icon, action) = &cat_defs[idx];
                        let sz = self.storage_scan.cat_bytes[*cid];
                        let fcnt = self.storage_scan.cat_files[*cid];
                        let pct = (((sz as u128) * 100) / (cap_bytes as u128)).min(100) as u8;
                        blocks.push(Block::StorageCategoryRow {
                            rect: Rect::new(x, y, w, cat_row_h),
                            id: ID_STOR_CAT_BASE + (*cid as WidgetId),
                            title: self.loc.tr(tkey, tdef),
                            subtitle: format!("{} {}", fcnt, files_word),
                            size_label: format_bytes_human(sz),
                            pct,
                            color: *color,
                            icon: *icon,
                            action: action.clone(),
                        });
                        y += cat_row_h + 6;
                    }
                    y += 4;

                    // 4. Separate Storage Maintenance & Hardware Information SubPages
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_hw_section", "Maintenance & Hardware"),
                        None,
                    );
                    let maint_badge = if self.trash_items > 0 {
                        format!("{} {}", self.trash_items, self.loc.tr("settings.storage.trash_short", "Trash"))
                    } else {
                        self.selected_storage_volume()
                            .map(|v| v.fs_kind.clone())
                            .unwrap_or_else(|| String::from("AFS"))
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_STOR_MAINT_SUB,
                        title: self.loc.tr("settings.storage.maint", "Storage Maintenance"),
                        desc: self.loc.tr(
                            "settings.storage.maint_desc",
                            "Trash cleanup, temp files, disk cache sync and filesystem verification",
                        ),
                        badge: maint_badge,
                        icon: IconId::Sliders,
                        sub: SubScreen::StorageMaintenance,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let fs_badge = self
                        .selected_storage_volume()
                        .map(|v| v.fs_kind.clone())
                        .unwrap_or_else(|| String::from("AFS"));
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_STOR_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.storage.hw_desc",
                            "AHCI/NVMe disks, mounted filesystems and volume details",
                        ),
                        badge: fs_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::StorageHardware,
                    });
                }
            }
            _ => {}
        }
        *blocks_out = blocks;
        *y_out = y;
    }
}
