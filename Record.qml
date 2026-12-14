import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services
import qs.Widgets
import qs.Modules.Plugins
import qs.DCommon.Widgets

// Screen recorder widget. The `dms-record` helper starts and stops wf-recorder and handles
// audio; this file is the UI. The bar pill shows a live timer, and clicking it while
// recording stops the recording.
PluginComponent {
    id: root

    readonly property string helper: pluginData.helperPath || (Quickshell.env("HOME") + "/.local/bin/dms-record")
    readonly property string saveDir: pluginData.saveDir || ""

    // Choices made in the popout; they start from the plugin settings.
    property string area: pluginData.area || "screen"
    property string audio: pluginData.audio || "none"
    property string quality: pluginData.quality || "medium"
    property int fps: pluginData.fps ?? 30
    property int countdown: pluginData.countdown ?? 3

    readonly property var areas: [{ id: "screen", label: "Screen" }, { id: "region", label: "Region" }]
    readonly property var audios: [{ id: "none", label: "No sound" }, { id: "system", label: "System" }, { id: "mic", label: "Microphone" }, { id: "both", label: "Both" }]
    readonly property var qualities: ["low", "medium", "high"]
    readonly property var rates: [30, 60]
    readonly property var countdowns: [0, 3, 5]

    property bool available: true
    property bool recording: false
    property bool starting: false
    property real startedMs: 0
    property int elapsed: 0
    property string lastError: ""
    property string lastFile: ""
    property var recent: []

    function clock(s) {
        const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), x = s % 60;
        return (h ? h + ":" + (m < 10 ? "0" : "") : "") + m + ":" + (x < 10 ? "0" : "") + x;
    }

    // Popout choices survive a shell restart.
    function choose(key, value) {
        root[key] = value;
        if (pluginService) pluginService.savePluginState(pluginId, key, value);
    }
    function restoreChoices() {
        if (!pluginService) return;
        for (const key of ["area", "audio", "quality", "fps", "countdown"]) {
            const v = pluginService.loadPluginState(pluginId, key, null);
            if (v !== null) root[key] = v;
        }
    }
    onPluginServiceChanged: restoreChoices()

    function startRecording() {
        if (recording || starting) return;
        const a = [helper, "start", "--area", area, "--audio", audio, "--quality", quality, "--fps", String(fps), "--countdown", String(countdown)];
        if (pluginData.codec) a.push("--codec", pluginData.codec);
        if (pluginData.container) a.push("--container", pluginData.container);
        if (pluginData.encoder) a.push("--encoder", pluginData.encoder);
        if (pluginData.micGain !== undefined) a.push("--mic-gain", String(pluginData.micGain / 100));
        if (pluginData.systemGain !== undefined) a.push("--system-gain", String(pluginData.systemGain / 100));
        if (saveDir) a.push("--dir", saveDir);
        closePopout();                       // a region selector and the countdown need a clear screen
        lastError = "";
        starting = true;
        startProc.command = a;
        startProc.running = true;
    }

    function stopRecording() {
        if (!recording) return;
        stopProc.command = [helper, "stop"];
        stopProc.running = true;
    }

    function refreshStatus() {
        statusProc.command = [helper, "status"];
        statusProc.running = true;
    }

    function refreshRecent() {
        const a = [helper, "list", "--limit", "6"];
        if (saveDir) a.push("--dir", saveDir);
        listProc.command = a;
        listProc.running = true;
    }

    function openOwnPopout() {
        const action = pillClickAction;
        pillClickAction = null;
        triggerPopout();
        pillClickAction = action;
    }

    pillClickAction: () => { if (root.recording) root.stopRecording(); else root.openOwnPopout(); }
    pillRightClickAction: () => root.openOwnPopout()

    function parse(text) { try { return JSON.parse(text.trim().split("\n").pop()); } catch (e) { return null; } }

    Process {
        id: startProc
        stdout: StdioCollector {
            onStreamFinished: {
                const j = root.parse(text);
                if (j && j.status === "error") root.lastError = j.error;
            }
        }
        onExited: code => {
            root.starting = false;
            root.refreshStatus();
        }
        // A missing program reports no exit, only that it is not running.
        property bool launched: false
        onStarted: launched = true
        onRunningChanged: {
            if (running) return;
            if (!launched) {
                root.starting = false;
                root.lastError = "dms-record is not installed: run install.sh";
            }
            launched = false;
        }
    }
    Process {
        id: stopProc
        stdout: StdioCollector {
            onStreamFinished: {
                const j = root.parse(text);
                if (j && j.status === "error") root.lastError = j.error;
                if (j && j.file) root.lastFile = j.file;
            }
        }
        onExited: code => { root.recording = false; root.refreshStatus(); root.refreshRecent(); }
    }
    Process {
        id: statusProc
        stdout: StdioCollector {
            onStreamFinished: {
                const j = root.parse(text);
                if (!j) { root.available = false; return; }
                root.available = j.recording === true || j.recorder !== false;
                if (j.recording) {
                    root.recording = true;
                    root.elapsed = j.seconds;
                    root.startedMs = Date.now() - j.seconds * 1000;
                } else {
                    root.recording = false;
                }
            }
        }
        property bool launched: false
        onStarted: launched = true
        onRunningChanged: {
            if (running) return;
            if (!launched) {
                root.available = false;
                root.lastError = "dms-record is not installed: run install.sh";
            }
            launched = false;
        }
    }
    Process {
        id: listProc
        stdout: StdioCollector {
            onStreamFinished: { try { root.recent = JSON.parse(text); } catch (e) { root.recent = []; } }
        }
    }

    // A key binding can start or stop a recording behind the widget's back. Reading the helper's
    // state file costs no process; `status` runs only when the file disagrees with what is shown.
    FileView {
        id: stateFile
        path: (Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/dms-record/state"
        blockAllReads: true
        printErrors: false
    }
    property int ticks: 0
    Timer {
        interval: 2000
        repeat: true
        running: true
        onTriggered: {
            if (root.starting || statusProc.running) return;
            stateFile.reload();
            const present = (stateFile.text() || "").length > 0;
            // While recording, also check now and then that the recorder is still alive.
            const check = root.recording && ++root.ticks % 5 === 0;
            if (present !== root.recording || check) {
                root.refreshStatus();
                if (!present) root.refreshRecent();
            }
        }
    }

    // The timer runs only while recording.
    Timer {
        interval: 1000
        repeat: true
        running: root.recording
        onTriggered: root.elapsed = Math.floor((Date.now() - root.startedMs) / 1000)
    }

    Component.onCompleted: { restoreChoices(); refreshStatus(); refreshRecent(); }

    // ── Bar ──
    component PillContent: Row {
        spacing: Theme.spacingXS
        DIcon {
            name: root.recording ? "fiber_manual_record" : root.starting ? "hourglass_top" : "videocam"
            size: Theme.barIconSize(root.barThickness, -4)
            color: root.recording ? Theme.error : root.lastError ? Theme.warning : Theme.primary
            anchors.verticalCenter: parent.verticalCenter
            SequentialAnimation on opacity {
                running: root.recording
                loops: Animation.Infinite
                NumberAnimation { to: 0.35; duration: 700; easing.type: Easing.InOutSine }
                NumberAnimation { to: 1; duration: 700; easing.type: Easing.InOutSine }
                onStopped: parent.opacity = 1
            }
        }
        StyledText {
            visible: root.recording && !root.isVertical
            text: root.clock(root.elapsed)
            font.pixelSize: Theme.barTextSize(root.barThickness, root.barConfig?.fontScale)
            font.features: { "tnum": 1 }
            color: Theme.error
            anchors.verticalCenter: parent.verticalCenter
        }
    }
    horizontalBarPill: Component { PillContent {} }
    verticalBarPill: Component { PillContent {} }

    // ── Popout ──
    popoutWidth: 400
    popoutContent: Component {
        PopoutComponent {
            headerText: "Record"
            detailsText: root.recording ? "Recording " + root.clock(root.elapsed) : (root.lastError || "Ready")
            showCloseButton: false
            onVisibleChanged: if (visible) { root.refreshStatus(); root.refreshRecent(); }

            Column {
                width: parent.width
                spacing: Theme.spacingM

                StyledRect {
                    width: parent.width
                    height: warn.implicitHeight + Theme.spacingM * 2
                    radius: Theme.cornerRadius
                    visible: !root.available
                    color: Theme.withAlpha(Theme.warning, 0.14)
                    StyledText {
                        id: warn
                        anchors.fill: parent
                        anchors.margins: Theme.spacingM
                        wrapMode: Text.WordWrap
                        text: root.lastError.indexOf("dms-record") === 0 ? root.lastError : "wf-recorder is not installed.\nOn Arch: sudo pacman -S wf-recorder"
                        font.pixelSize: Theme.fontSizeSmall
                        color: Theme.surfaceText
                    }
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    visible: !root.recording
                    StyledText { text: "Area"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    DButtonGroup {
                        width: parent.width
                        checkEnabled: false
                        arrowKeysSelect: false
                        model: root.areas.map(a => a.label)
                        currentIndex: Math.max(0, root.areas.findIndex(a => a.id === root.area))
                        onSelectionChanged: (index, selected) => { if (selected) root.choose("area", root.areas[index].id); }
                    }
                }
                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    visible: !root.recording
                    StyledText { text: "Sound"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    DButtonGroup {
                        width: parent.width
                        checkEnabled: false
                        arrowKeysSelect: false
                        model: root.audios.map(a => a.label)
                        currentIndex: Math.max(0, root.audios.findIndex(a => a.id === root.audio))
                        onSelectionChanged: (index, selected) => { if (selected) root.choose("audio", root.audios[index].id); }
                    }
                }
                Row {
                    width: parent.width
                    spacing: Theme.spacingM
                    visible: !root.recording
                    Column {
                        width: (parent.width - Theme.spacingM) / 2
                        spacing: Theme.spacingXS
                        StyledText { text: "Quality"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                        DButtonGroup {
                            width: parent.width
                            checkEnabled: false
                            arrowKeysSelect: false
                            model: ["Low", "Med", "High"]
                            currentIndex: root.qualities.indexOf(root.quality)
                            onSelectionChanged: (index, selected) => { if (selected) root.choose("quality", root.qualities[index]); }
                        }
                    }
                    Column {
                        width: (parent.width - Theme.spacingM) / 2
                        spacing: Theme.spacingXS
                        StyledText { text: "Frame rate"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                        DButtonGroup {
                            width: parent.width
                            checkEnabled: false
                            arrowKeysSelect: false
                            model: root.rates.map(r => r + " fps")
                            currentIndex: root.rates.indexOf(root.fps)
                            onSelectionChanged: (index, selected) => { if (selected) root.choose("fps", root.rates[index]); }
                        }
                    }
                }
                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    visible: !root.recording
                    StyledText { text: "Countdown"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    DButtonGroup {
                        width: parent.width
                        checkEnabled: false
                        arrowKeysSelect: false
                        model: root.countdowns.map(c => c === 0 ? "None" : c + " s")
                        currentIndex: root.countdowns.indexOf(root.countdown)
                        onSelectionChanged: (index, selected) => { if (selected) root.choose("countdown", root.countdowns[index]); }
                    }
                }

                StyledRect {
                    width: parent.width
                    height: 52
                    radius: Theme.cornerRadius
                    enabled: root.available && !root.starting
                    opacity: enabled ? 1 : 0.5
                    color: root.recording ? Theme.error : Theme.primary
                    Row {
                        anchors.centerIn: parent
                        spacing: Theme.spacingS
                        DIcon { name: root.recording ? "stop" : "fiber_manual_record"; size: 22; color: root.recording ? Theme.surface : Theme.primaryText; anchors.verticalCenter: parent.verticalCenter }
                        StyledText {
                            text: root.recording ? "Stop  " + root.clock(root.elapsed) : "Start recording"
                            font.pixelSize: Theme.fontSizeMedium
                            font.weight: Font.DemiBold
                            color: root.recording ? Theme.surface : Theme.primaryText
                            anchors.verticalCenter: parent.verticalCenter
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.recording ? root.stopRecording() : root.startRecording()
                    }
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    visible: root.recent.length > 0 && !root.recording
                    StyledText { text: "Recent"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    Repeater {
                        model: root.recent.slice(0, 5)
                        delegate: StyledRect {
                            id: row
                            required property var modelData
                            width: parent.width
                            height: 40
                            radius: Theme.cornerRadiusS
                            color: rowMouse.containsMouse ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
                            DIcon { id: ic; name: "movie"; size: 18; color: Theme.primary; anchors.left: parent.left; anchors.leftMargin: Theme.spacingM; anchors.verticalCenter: parent.verticalCenter }
                            StyledText {
                                anchors.left: ic.right
                                anchors.leftMargin: Theme.spacingS
                                anchors.right: sz.left
                                anchors.verticalCenter: parent.verticalCenter
                                text: row.modelData.name
                                elide: Text.ElideMiddle
                                font.pixelSize: Theme.fontSizeSmall
                                color: Theme.surfaceText
                            }
                            StyledText {
                                id: sz
                                anchors.right: parent.right
                                anchors.rightMargin: Theme.spacingM
                                anchors.verticalCenter: parent.verticalCenter
                                text: (row.modelData.bytes / 1048576).toFixed(1) + " MB"
                                font.pixelSize: Theme.fontSizeSmall
                                color: Theme.surfaceVariantText
                            }
                            MouseArea {
                                id: rowMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                cursorShape: Qt.PointingHandCursor
                                onClicked: mouse => {
                                    if (mouse.button === Qt.RightButton) { Quickshell.execDetached(["dms", "trash", "put", row.modelData.path]); root.recent = root.recent.filter(r => r.path !== row.modelData.path); }
                                    else { Quickshell.execDetached(["xdg-open", row.modelData.path]); root.closePopout(); }
                                }
                            }
                        }
                    }
                    StyledText { text: "Click plays, right click moves to trash"; font.pixelSize: Theme.fontSizeSmall; color: Theme.surfaceVariantText }
                }
            }
        }
    }
}
