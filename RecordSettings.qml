import QtQuick
import qs.Common
import qs.Modules.Plugins
import qs.Widgets

PluginSettings {
    id: root
    pluginId: "dmsRecord"

    StringSetting { settingKey: "saveDir"; label: "Save folder"; description: "Empty uses ~/Videos/Recordings"; placeholder: "~/Videos/Recordings"; defaultValue: "" }
    SelectionSetting {
        settingKey: "audio"
        label: "Sound by default"
        options: [
            { label: "No sound", value: "none" },
            { label: "System sound", value: "system" },
            { label: "Microphone", value: "mic" },
            { label: "System sound and microphone", value: "both" }
        ]
        defaultValue: "none"
    }
    SliderSetting { settingKey: "systemGain"; label: "System sound volume"; description: "Used when mixing system sound and microphone"; minimum: 0; maximum: 300; defaultValue: 100; unit: "%" }
    SliderSetting { settingKey: "micGain"; label: "Microphone volume"; description: "Used when mixing system sound and microphone"; minimum: 0; maximum: 300; defaultValue: 100; unit: "%" }
    SelectionSetting {
        settingKey: "codec"
        label: "Video codec"
        options: [
            { label: "H.264 (works everywhere)", value: "h264" },
            { label: "H.265 (smaller files)", value: "h265" },
            { label: "VP9 (WebM)", value: "vp9" }
        ]
        defaultValue: "h264"
    }
    SelectionSetting {
        settingKey: "container"
        label: "File type"
        options: [
            { label: "MP4", value: "mp4" },
            { label: "MKV", value: "mkv" },
            { label: "WebM (needs VP9)", value: "webm" }
        ]
        defaultValue: "mp4"
    }
    SelectionSetting {
        settingKey: "encoder"
        label: "Encoder"
        description: "VAAPI uses the GPU and keeps the CPU free, if your hardware supports it"
        options: [
            { label: "Software (CPU)", value: "software" },
            { label: "VAAPI (GPU)", value: "vaapi" }
        ]
        defaultValue: "software"
    }
    StringSetting { settingKey: "helperPath"; label: "dms-record path"; description: "Empty uses ~/.local/bin/dms-record"; placeholder: "~/.local/bin/dms-record"; defaultValue: "" }
}
