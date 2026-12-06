# Preserve kotlinx.serialization models & companion serializers
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.SerializationKt
-keep,includedescriptorclasses class io.anything.share.**$$serializer { *; }
-keepclassmembers class io.anything.share.** {
    *** Companion;
}
-keepclasseswithmembers class io.anything.share.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep class io.anything.share.protocol.** { *; }
-keep class io.anything.share.security.** { *; }
-keep class io.anything.share.discovery.** { *; }

# BouncyCastle & OkHttp / Okio
-keep class org.bouncycastle.** { *; }
-dontwarn org.bouncycastle.**
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn org.conscrypt.**
-dontwarn org.openjsse.**
-dontwarn javax.annotation.**
