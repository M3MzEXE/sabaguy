package app.sabaguy.mobile

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat

/**
 * A thin WebView shell for the Sabaguy mobile client served by the PC.
 * Chat, models and files live on the PC; the phone supplies camera, mic and
 * speakers during calls, and attachments from local storage.
 */
class MainActivity : AppCompatActivity() {

    private lateinit var webView: WebView
    private lateinit var container: FrameLayout
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var loadedOnce = false

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { /* results handled by WebChromeClient.PermissionRequest */ }

    private val fileLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val cb = fileCallback
        fileCallback = null
        if (result.resultCode == RESULT_OK) {
            val uri = result.data?.data
            cb?.onReceiveValue(if (uri != null) arrayOf(uri) else emptyArray())
        } else {
            cb?.onReceiveValue(emptyArray())
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        requestNeededPermissions()

        container = FrameLayout(this)
        setContentView(container)
        if (savedInstanceState != null && ::webView.isInitialized) {
            container.addView(webView)
        } else {
            showSetup()
        }
    }

    private fun requestNeededPermissions() {
        val needed = mutableListOf(Manifest.permission.INTERNET)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            listOf(Manifest.permission.CAMERA, Manifest.permission.RECORD_AUDIO)
                .filter {
                    ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
                }
                .let { needed.addAll(it) }
        }
        if (needed.size > 1) {
            permissionLauncher.launch(needed.toTypedArray())
        }
    }

    private fun showSetup() {
        val prefs = getSharedPreferences("sabaguy", MODE_PRIVATE)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            val pad = dp(24)
            setPadding(pad, pad, pad, pad)
        }
        val title = TextView(this).apply {
            text = "Sabaguy"
            textSize = 28f
            setPadding(0, 0, 0, dp(8))
        }
        val subtitle = TextView(this).apply {
            text = "Enter your PC's address and port. On the PC, enable Settings → Mobile link first."
            textSize = 14f
            setPadding(0, 0, 0, dp(24))
        }
        val hostField = EditText(this).apply {
            hint = "PC address (e.g. 192.168.1.20)"
            setText(prefs.getString("host", ""))
            inputType = android.text.InputType.TYPE_CLASS_TEXT or
                android.text.InputType.TYPE_TEXT_VARIATION_URI
        }
        val portField = EditText(this).apply {
            hint = "port (default 7357)"
            setText(prefs.getString("port", "7357"))
            inputType = android.text.InputType.TYPE_CLASS_NUMBER
        }
        val connect = Button(this).apply {
            text = "Connect"
            setOnClickListener {
                val host = hostField.text.toString().trim()
                val port = portField.text.toString().trim().ifEmpty { "7357" }
                if (host.isNotEmpty()) {
                    prefs.edit()
                        .putString("host", host)
                        .putString("port", port)
                        .apply()
                    loadClient(host, port)
                }
            }
        }
        listOf(title, subtitle, hostField, portField, connect).forEach {
            val params = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
            params.bottomMargin = dp(12)
            layout.addView(it, params)
        }
        container.addView(layout)
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun loadClient(host: String, port: String) {
        container.removeAllViews()
        webView = WebView(this)
        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            cacheMode = WebSettings.LOAD_DEFAULT
            allowFileAccess = true
            allowContentAccess = true
            setSupportZoom(false)
        }
        webView.webViewClient = object : WebViewClient() {
            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: WebResourceError
            ) {
                showLoadError(error.description?.toString() ?: "connection failed")
            }
        }
        webView.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest) {
                // Grant camera + mic to the call screen (processing stays on the PC).
                request.grant(request.resources)
            }

            override fun onShowFileChooser(
                webView: WebView,
                filePathCallback: ValueCallback<Array<Uri>>,
                fileChooserParams: FileChooserParams
            ): Boolean {
                fileCallback?.onReceiveValue(emptyArray())
                fileCallback = filePathCallback
                val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                }
                fileLauncher.launch(intent)
                return true
            }
        }
        webView.layoutParams = FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT
        )
        container.addView(webView)
        webView.loadUrl("http://$host:$port/")
        loadedOnce = true
    }

    override fun onBackPressed() {
        if (::webView.isInitialized && webView.canGoBack()) {
            webView.goBack()
        } else if (loadedOnce) {
            showSetup()
            loadedOnce = false
        } else {
            super.onBackPressed()
        }
    }

    private fun showLoadError(message: String) {
        container.removeAllViews()
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            val pad = dp(24)
            setPadding(pad, pad, pad, pad)
        }
        val title = TextView(this).apply {
            text = "Can't reach the PC"
            textSize = 20f
            setPadding(0, 0, 0, dp(8))
        }
        val detail = TextView(this).apply {
            text = "$message\n\nCheck that the PC is on, that Settings → Mobile link is enabled, and that this phone is on the same network."
            textSize = 14f
            setPadding(0, 0, 0, dp(16))
        }
        val retry = Button(this).apply {
            text = "Try again"
            setOnClickListener { showSetup() }
        }
        layout.addView(title)
        layout.addView(detail)
        layout.addView(retry)
        container.addView(layout)
    }

    override fun onDestroy() {
        if (::webView.isInitialized) {
            container.removeView(webView)
            webView.destroy()
        }
        super.onDestroy()
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()
}
