package tv.niertv.app

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.PixelFormat
import android.net.Uri
import android.opengl.GLSurfaceView
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.GestureDetector
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceView
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackGroup
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

class MainActivity : Activity() {
    private lateinit var rootLayout: FrameLayout
    private lateinit var videoSurface: SurfaceView
    private lateinit var glView: NierGlView
    private var exoPlayer: ExoPlayer? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var isTvDevice = false
    private var aspectMode = 0
    private var videoWidth = 0
    private var videoHeight = 0

    private data class TrackRef(val group: TrackGroup, val trackIndex: Int, val lang: String, val title: String)
    private var audioRefs: List<TrackRef> = emptyList()
    private var textRefs: List<TrackRef> = emptyList()
    private var pendingTracksJson: String? = null
    private var lastErrorMsg: String? = null

    private val stateSyncTask = object : Runnable {
        override fun run() {
            syncExoStateToNative()
            mainHandler.postDelayed(this, 100L)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val uiModeMgr = getSystemService(Context.UI_MODE_SERVICE) as UiModeManager
        isTvDevice = uiModeMgr.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION ||
            packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)

        val assetDir = unpackBundledFonts()
        val metrics = resources.displayMetrics
        NativeBridge.nativeInit(
            filesDir.absolutePath,
            assetDir.absolutePath,
            cacheDir.absolutePath,
            "${Build.MANUFACTURER} ${Build.MODEL}".trim(),
            isTvDevice,
            metrics.widthPixels.coerceAtLeast(1),
            metrics.heightPixels.coerceAtLeast(1)
        )

        rootLayout = FrameLayout(this).apply {
            setBackgroundColor(0xFF16181B.toInt())
        }

        // Bottom hardware video underlay surface (Media3 / ExoPlayer)
        videoSurface = SurfaceView(this)
        rootLayout.addView(
            videoSurface,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
                Gravity.CENTER
            )
        )

        // Top transparent RGBA8888 GLES2 overlay (Nier TV UI + Arabic RTL subtitles)
        glView = NierGlView(this)
        rootLayout.addView(
            glView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        setContentView(rootLayout)
        fitUiAboveKeyboard()
        hideSystemBars()
        initExoPlayer()
        mainHandler.post(stateSyncTask)
    }

    private fun unpackBundledFonts(): File {
        val outRoot = File(filesDir, "assets")
        val fontsDir = File(outRoot, "fonts")
        if (!fontsDir.exists()) {
            fontsDir.mkdirs()
        }
        for (name in listOf("InterVariable.ttf", "NotoSansArabic.ttf")) {
            val target = File(fontsDir, name)
            if (!target.exists() || target.length() == 0L) {
                try {
                    assets.open("fonts/$name").use { input ->
                        target.outputStream().use { output -> input.copyTo(output) }
                    }
                } catch (_: Exception) {
                }
            }
        }
        return outRoot
    }

    private fun initExoPlayer() {
        val httpFactory = DefaultHttpDataSource.Factory()
            .setAllowCrossProtocolRedirects(true)
            .setConnectTimeoutMs(15_000)
            .setReadTimeoutMs(30_000)
            .setUserAgent("NierTV/${BuildConfig.VERSION_NAME} (Android)")

        val mediaFactory = DefaultMediaSourceFactory(this)
            .setDataSourceFactory(httpFactory)

        val player = ExoPlayer.Builder(this)
            .setMediaSourceFactory(mediaFactory)
            .build()

        player.setVideoSurfaceView(videoSurface)
        player.addListener(object : Player.Listener {
            override fun onVideoSizeChanged(videoSize: VideoSize) {
                videoWidth = videoSize.width
                videoHeight = videoSize.height
                applyVideoSurfaceAspect()
            }

            override fun onTracksChanged(tracks: Tracks) {
                val auds = mutableListOf<TrackRef>()
                val subs = mutableListOf<TrackRef>()
                val audArr = JSONArray()
                val subArr = JSONArray()
                for (group in tracks.groups) {
                    if (group.type == C.TRACK_TYPE_AUDIO) {
                        for (i in 0 until group.length) {
                            if (!group.isTrackSupported(i)) continue
                            val fmt = group.getTrackFormat(i)
                            val lang = fmt.language ?: ""
                            val title = fmt.label ?: fmt.codecs ?: ""
                            auds.add(TrackRef(group.mediaTrackGroup, i, lang, title))
                            audArr.put(JSONObject().put("lang", lang).put("title", title))
                        }
                    } else if (group.type == C.TRACK_TYPE_TEXT) {
                        for (i in 0 until group.length) {
                            if (!group.isTrackSupported(i)) continue
                            val fmt = group.getTrackFormat(i)
                            val lang = fmt.language ?: ""
                            val title = fmt.label ?: ""
                            subs.add(TrackRef(group.mediaTrackGroup, i, lang, title))
                            subArr.put(JSONObject().put("lang", lang).put("title", title))
                        }
                    }
                }
                audioRefs = auds
                textRefs = subs
                pendingTracksJson = JSONObject()
                    .put("audio", audArr)
                    .put("text", subArr)
                    .toString()
            }

            override fun onPlayerError(error: PlaybackException) {
                lastErrorMsg = error.errorCodeName
                syncExoStateToNative()
            }
        })
        exoPlayer = player
    }

    private fun syncExoStateToNative() {
        val p = exoPlayer ?: return
        val stateCode = when {
            lastErrorMsg != null -> 6
            p.playbackState == Player.STATE_IDLE -> 0
            p.playbackState == Player.STATE_BUFFERING -> if (p.currentPosition <= 0L) 1 else 2
            p.playbackState == Player.STATE_ENDED -> 5
            p.playbackState == Player.STATE_READY -> if (p.playWhenReady) 3 else 4
            else -> 0
        }
        val posSec = if (p.currentPosition >= 0) p.currentPosition / 1000.0 else 0.0
        val durSec = if (p.duration != C.TIME_UNSET && p.duration > 0) p.duration / 1000.0 else 0.0
        val bufSec = if (p.bufferedPosition >= 0) p.bufferedPosition / 1000.0 else 0.0

        val curAud = findSelectedTrackIndex(p, C.TRACK_TYPE_AUDIO, audioRefs)
        val curText = findSelectedTrackIndex(p, C.TRACK_TYPE_TEXT, textRefs)
        val tracks = pendingTracksJson
        pendingTracksJson = null

        NativeBridge.nativeUpdateVideoState(
            stateCode,
            posSec,
            durSec,
            bufSec,
            videoWidth,
            videoHeight,
            curAud,
            curText,
            tracks,
            lastErrorMsg
        )
    }

    private fun findSelectedTrackIndex(p: ExoPlayer, trackType: Int, refs: List<TrackRef>): Int {
        for (group in p.currentTracks.groups) {
            if (group.type != trackType) continue
            for (i in 0 until group.length) {
                if (group.isTrackSelected(i)) {
                    val found = refs.indexOfFirst { it.group == group.mediaTrackGroup && it.trackIndex == i }
                    if (found >= 0) return found
                }
            }
        }
        return if (trackType == C.TRACK_TYPE_TEXT) -1 else 0
    }

    internal fun handleNativeCommands(jsonStr: String) {
        val arr = try {
            JSONArray(jsonStr)
        } catch (_: Exception) {
            return
        }
        for (i in 0 until arr.length()) {
            val obj = arr.optJSONObject(i) ?: continue
            when (obj.optString("cmd")) {
                "load" -> {
                    val url = obj.optString("url")
                    val startMs = obj.optLong("startMs", 0L)
                    val vol = if (obj.isNull("volume")) -1 else obj.optInt("volume", -1)
                    lastErrorMsg = null
                    audioRefs = emptyList()
                    textRefs = emptyList()
                    val p = exoPlayer ?: continue
                    if (vol in 0..100) {
                        p.volume = vol / 100f
                    } else {
                        p.volume = 1f
                    }
                    // Disable embedded subtitles by default so Nier TV renders clean Arabic/EN RTL subtitles
                    p.trackSelectionParameters = p.trackSelectionParameters
                        .buildUpon()
                        .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                        .build()
                    p.setMediaItem(MediaItem.fromUri(Uri.parse(url)), startMs.coerceAtLeast(0L))
                    p.prepare()
                    p.playWhenReady = true
                }
                "unload" -> {
                    lastErrorMsg = null
                    exoPlayer?.stop()
                    exoPlayer?.clearMediaItems()
                }
                "pause" -> exoPlayer?.playWhenReady = false
                "play" -> exoPlayer?.playWhenReady = true
                "seek" -> {
                    val posMs = obj.optLong("posMs", 0L).coerceAtLeast(0L)
                    exoPlayer?.seekTo(posMs)
                }
                "selectAudio" -> {
                    val idx = obj.optInt("index", -1)
                    val ref = audioRefs.getOrNull(idx) ?: continue
                    val p = exoPlayer ?: continue
                    p.trackSelectionParameters = p.trackSelectionParameters
                        .buildUpon()
                        .setOverrideForType(TrackSelectionOverride(ref.group, listOf(ref.trackIndex)))
                        .build()
                }
                "selectText" -> {
                    val idx = obj.optInt("index", -1)
                    val p = exoPlayer ?: continue
                    val b = p.trackSelectionParameters.buildUpon()
                    if (idx < 0) {
                        b.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                    } else {
                        val ref = textRefs.getOrNull(idx)
                        if (ref != null) {
                            b.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
                            b.setOverrideForType(TrackSelectionOverride(ref.group, listOf(ref.trackIndex)))
                        }
                    }
                    p.trackSelectionParameters = b.build()
                }
                "aspect" -> {
                    aspectMode = obj.optInt("mode", 0)
                    applyVideoSurfaceAspect()
                }
                "volume" -> {
                    val v = obj.optInt("value", 100).coerceIn(0, 100)
                    exoPlayer?.volume = v / 100f
                }
                "keyboard" -> {
                    val show = obj.optBoolean("show", false)
                    val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                    if (show) {
                        glView.requestFocus()
                        imm.showSoftInput(glView, InputMethodManager.SHOW_IMPLICIT)
                    } else {
                        imm.hideSoftInputFromWindow(glView.windowToken, 0)
                        hideSystemBars()
                    }
                }
                "keepScreenOn" -> {
                    if (obj.optBoolean("enable", false)) {
                        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    } else {
                        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    }
                }
                "exit" -> finish()
            }
        }
    }

    private fun applyVideoSurfaceAspect() {
        val parentW = rootLayout.width.takeIf { it > 0 } ?: resources.displayMetrics.widthPixels
        val parentH = rootLayout.height.takeIf { it > 0 } ?: resources.displayMetrics.heightPixels
        if (videoWidth <= 0 || videoHeight <= 0) {
            videoSurface.layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
                Gravity.CENTER
            )
            return
        }
        val videoAspect = videoWidth.toFloat() / videoHeight.toFloat()
        val screenAspect = parentW.toFloat() / parentH.toFloat()
        var targetW = parentW
        var targetH = parentH
        when (aspectMode) {
            1 -> {
                // Fill (center crop)
                if (videoAspect > screenAspect) {
                    targetW = (parentH * videoAspect).toInt()
                } else {
                    targetH = (parentW / videoAspect).toInt()
                }
            }
            2 -> {
                // Zoom (+16%)
                val baseW: Int
                val baseH: Int
                if (videoAspect > screenAspect) {
                    baseW = parentW
                    baseH = (parentW / videoAspect).toInt()
                } else {
                    baseH = parentH
                    baseW = (parentH * videoAspect).toInt()
                }
                targetW = (baseW * 1.16f).toInt()
                targetH = (baseH * 1.16f).toInt()
            }
            else -> {
                // Original (aspect fit)
                if (videoAspect > screenAspect) {
                    targetH = (parentW / videoAspect).toInt()
                } else {
                    targetW = (parentH * videoAspect).toInt()
                }
            }
        }
        videoSurface.layoutParams = FrameLayout.LayoutParams(targetW, targetH, Gravity.CENTER)
    }

    /** Shrinks the UI surface to the area above the soft keyboard so the focused text box stays visible. */
    private fun fitUiAboveKeyboard() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        rootLayout.setOnApplyWindowInsetsListener { _, insets ->
            val imeBottom = insets.getInsets(android.view.WindowInsets.Type.ime()).bottom
            val lp = glView.layoutParams as FrameLayout.LayoutParams
            if (lp.bottomMargin != imeBottom) {
                lp.bottomMargin = imeBottom
                glView.layoutParams = lp
            }
            insets
        }
    }

    @Suppress("DEPRECATION")
    private fun hideSystemBars() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let { ctl ->
                ctl.hide(
                    android.view.WindowInsets.Type.statusBars() or
                        android.view.WindowInsets.Type.navigationBars()
                )
                ctl.systemBarsBehavior =
                    android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or View.SYSTEM_UI_FLAG_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                )
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.action == KeyEvent.ACTION_DOWN) {
            if (event.keyCode == KeyEvent.KEYCODE_DEL) {
                NativeBridge.nativeOnTextBackspace()
                return true
            }
            val uni = event.unicodeChar
            if (uni >= 32 && !event.isCtrlPressed && !event.isAltPressed) {
                // Allow physical/IME typing when text screen is active; fallback to remote nav otherwise.
                if (event.keyCode != KeyEvent.KEYCODE_ENTER && event.keyCode != KeyEvent.KEYCODE_DPAD_CENTER) {
                    NativeBridge.nativeOnTextChar(uni)
                }
            }
            if (NativeBridge.nativeOnKeyDown(event.keyCode, event.repeatCount > 0, SystemClock.uptimeMillis())) {
                return true
            }
        } else if (event.action == KeyEvent.ACTION_UP) {
            if (NativeBridge.nativeOnKeyUp(event.keyCode)) {
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onResume() {
        super.onResume()
        hideSystemBars()
        glView.onResume()
    }

    override fun onPause() {
        exoPlayer?.playWhenReady = false
        glView.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        mainHandler.removeCallbacks(stateSyncTask)
        exoPlayer?.release()
        exoPlayer = null
        NativeBridge.nativeShutdown()
        super.onDestroy()
    }

    private inner class NierGlView(ctx: Context) : GLSurfaceView(ctx), GLSurfaceView.Renderer {
        private var dragStartX = 0f
        private var dragStartY = 0f
        private var dragging = false

        private val gestureDetector = GestureDetector(
            ctx,
            object : GestureDetector.SimpleOnGestureListener() {
                override fun onDown(e: MotionEvent): Boolean = true

                override fun onSingleTapUp(e: MotionEvent): Boolean {
                    NativeBridge.nativeOnTouchTap(e.x, e.y)
                    return true
                }

                override fun onLongPress(e: MotionEvent) {
                    NativeBridge.nativeOnTouchLongPress(e.x, e.y)
                }
            }
        )

        init {
            setEGLContextClientVersion(2)
            setEGLConfigChooser(8, 8, 8, 8, 0, 0)
            holder.setFormat(PixelFormat.TRANSLUCENT)
            setZOrderMediaOverlay(true)
            setRenderer(this)
            renderMode = RENDERMODE_CONTINUOUSLY
            isFocusable = true
            isFocusableInTouchMode = true
        }

        override fun onCheckIsTextEditor(): Boolean = true

        override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_ACTION_DONE
            outAttrs.inputType = EditorInfo.TYPE_CLASS_TEXT
            return object : BaseInputConnection(this, false) {
                override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                    text?.forEach { ch -> NativeBridge.nativeOnTextChar(ch.code) }
                    return true
                }

                override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                    repeat(beforeLength.coerceAtLeast(1)) { NativeBridge.nativeOnTextBackspace() }
                    return true
                }

                override fun performEditorAction(actionCode: Int): Boolean {
                    NativeBridge.nativeOnTextSubmit()
                    return true
                }
            }
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            gestureDetector.onTouchEvent(event)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    dragStartX = event.x
                    dragStartY = event.y
                    dragging = false
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = event.x - dragStartX
                    val dy = event.y - dragStartY
                    if (!dragging && (kotlin.math.abs(dx) > 18f || kotlin.math.abs(dy) > 18f)) {
                        dragging = true
                    }
                    if (dragging) {
                        NativeBridge.nativeOnTouchDrag(event.x, event.y, dx, dy, false)
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    if (dragging) {
                        val dx = event.x - dragStartX
                        val dy = event.y - dragStartY
                        NativeBridge.nativeOnTouchDrag(event.x, event.y, dx, dy, true)
                        dragging = false
                    }
                }
            }
            return true
        }

        override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
            NativeBridge.nativeOnSurfaceCreated()
        }

        override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
            NativeBridge.nativeOnSurfaceChanged(width, height)
            mainHandler.post { applyVideoSurfaceAspect() }
        }

        override fun onDrawFrame(gl: GL10?) {
            val cmds = NativeBridge.nativeOnDrawFrame(SystemClock.uptimeMillis())
            if (!cmds.isNullOrEmpty()) {
                mainHandler.post { handleNativeCommands(cmds) }
            }
        }
    }
}
