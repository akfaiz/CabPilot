package com.akfaiz.cabpilot.updates

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Build
import androidx.core.content.FileProvider
import com.akfaiz.cabpilot.core.domain.AppVersion
import java.io.File

/** What this copy of the app is, and the way to a newer one: Android's own installer, which asks the person first. */
class ApkInstaller(private val context: Context) {
    /** Null for a build that cannot be updated: a debug build has another signature than the releases. */
    fun installedVersion(): AppVersion? {
        if (context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0) return null
        return context.packageManager.getPackageInfo(context.packageName, 0).versionName?.let(AppVersion::parse)
    }

    /** The small APK where the device takes it, which is nearly everywhere. */
    fun fileName(version: AppVersion): String {
        val abi = if (Build.SUPPORTED_ABIS.firstOrNull() == "arm64-v8a") "arm64-v8a" else "universal"
        return "cabpilot-$version-android-$abi.apk"
    }

    /** Android refuses an APK that is not signed with the key of the installed app. */
    fun open(apk: File) {
        val address = FileProvider.getUriForFile(context, "${context.packageName}.updates", apk)
        context.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(address, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
