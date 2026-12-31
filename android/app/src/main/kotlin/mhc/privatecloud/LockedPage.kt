package mhc.privatecloud

import android.os.SystemClock
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.withResumed
import kotlinx.coroutines.launch
import mhc.privatecloud.logic.PageLock
import mhc.privatecloud.logic.PageLockView

/**
 * A page with critical settings: it asks for biometrics or the screen lock once per visit (docs/design.md). [content]
 * exists only after that. If the page locks again, [content] stays with its input, but nobody sees or reaches it. A dialog
 * is a window of its own, so [content] must show one only while `isOpen`.
 */
@Composable
fun LockedPage(title: String, content: @Composable (isOpen: Boolean) -> Unit) {
    val activity = LocalActivity.current ?: return
    // Never in a saved state: a new process asks again.
    val lock = remember { PageLock(DevicePresence(activity, title), SystemClock::elapsedRealtime) }
    val view by lock.view.collectAsState()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val focus = LocalFocusManager.current
    val scope = rememberCoroutineScope()

    DisposableEffect(activity) {
        activity.setRecentsScreenshotEnabled(false) // the overview of Android would show the page although it is locked
        onDispose { activity.setRecentsScreenshotEnabled(true) }
    }
    LifecycleStartEffect(lock) {
        lock.appShown()
        onStopOrDispose { lock.appHidden() }
    }
    LaunchedEffect(view.isOpen) {
        if (!view.isOpen) {
            focus.clearFocus() // otherwise the keyboard still types into the hidden content
            lifecycle.withResumed {} // Android shows the dialog only for an App in front
            lock.unlock()
        }
    }
    Box {
        if (view.wasOpened) {
            // What has no place is not drawn, and neither touch nor focus nor a screen reader reaches it.
            Layout(content = { content(view.isOpen) }) { measurables, constraints ->
                val placeables = measurables.map { it.measure(constraints) }
                layout(constraints.maxWidth, constraints.maxHeight) {
                    if (view.isOpen) placeables.forEach { it.place(0, 0) }
                }
            }
        }
        if (!view.isOpen) LockScreen(title, view, onUnlock = { scope.launch { lock.unlock() } })
    }
}

@Composable
private fun LockScreen(title: String, view: PageLockView, onUnlock: () -> Unit) {
    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(24.dp),
    ) {
        Heading(title)
        Text(stringResource(R.string.page_lock_text), style = MaterialTheme.typography.bodyLarge)
        view.failure?.let { FailureText(it) }
        Button(onClick = onUnlock, enabled = !view.isAsking) { Text(stringResource(R.string.page_lock_open)) }
    }
}
