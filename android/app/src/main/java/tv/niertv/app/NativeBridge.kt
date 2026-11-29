package tv.niertv.app

object NativeBridge {
    init {
        System.loadLibrary("niertv")
    }

    @JvmStatic
    external fun nativeInit(
        dataDir: String,
        assetDir: String,
        cacheDir: String,
        deviceName: String,
        isTv: Boolean,
        width: Int,
        height: Int
    )

    @JvmStatic
    external fun nativeOnSurfaceCreated()

    @JvmStatic
    external fun nativeOnSurfaceChanged(width: Int, height: Int)

    @JvmStatic
    external fun nativeOnDrawFrame(nowMs: Long): String?

    @JvmStatic
    external fun nativeOnKeyDown(keyCode: Int, isRepeat: Boolean, nowMs: Long): Boolean

    @JvmStatic
    external fun nativeOnKeyUp(keyCode: Int): Boolean

    @JvmStatic
    external fun nativeOnTextChar(codePoint: Int)

    @JvmStatic
    external fun nativeOnTextBackspace()

    @JvmStatic
    external fun nativeOnTextSubmit()

    @JvmStatic
    external fun nativeOnTouchTap(px: Float, py: Float)

    @JvmStatic
    external fun nativeOnTouchLongPress(px: Float, py: Float)

    @JvmStatic
    external fun nativeOnTouchDrag(px: Float, py: Float, dx: Float, dy: Float, finished: Boolean)

    @JvmStatic
    external fun nativeUpdateVideoState(
        stateCode: Int,
        posSec: Double,
        durSec: Double,
        bufSec: Double,
        width: Int,
        height: Int,
        currentAudio: Int,
        currentText: Int,
        tracksJson: String?,
        errorMsg: String?
    )

    @JvmStatic
    external fun nativeShutdown()
}
