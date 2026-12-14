plugins {
    id("com.android.application")
    kotlin("android")
}

android {
    namespace = "app.sabaguy.mobile"
    compileSdk = 34
    defaultConfig {
        applicationId = "app.sabaguy.mobile"
        minSdk = 26
        targetSdk = 34
        versionCode = 1
        versionName = "2.5.2"
    }
    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("androidx.webkit:webkit:1.10.0")
}
