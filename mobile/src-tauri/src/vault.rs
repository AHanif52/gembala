//! SEC-45 (2): the phone's key on disk is sealed by the system's key store. Android: an AES-256-GCM key that lives in
//! AndroidKeyStore (hardware-backed where the phone has it) and never leaves it. File = 12-byte IV, then ciphertext.
// ponytail: iPhone has no build yet (FR-123 (11)); it refuses to make a key until its Keychain half exists

#[cfg(target_os = "android")]
mod imp {
    use jni::objects::{JByteArray, JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    const ALIAS: &str = "gembala-mobile";
    const ENCRYPT: i32 = 1;
    const DECRYPT: i32 = 2;

    pub(crate) fn with<T>(f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Option<T> {
        let vm = unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let r = f(&mut env);
        if r.is_err() {
            // a pending Java exception would crash the next call
            let _ = env.exception_clear();
        }
        r.ok()
    }

    fn key<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let provider = env.new_string("AndroidKeyStore")?;
        let alias = env.new_string(ALIAS)?;
        let ks = env.call_static_method("java/security/KeyStore", "getInstance", "(Ljava/lang/String;)Ljava/security/KeyStore;", &[(&provider).into()])?.l()?;
        env.call_method(&ks, "load", "(Ljava/security/KeyStore$LoadStoreParameter;)V", &[(&JObject::null()).into()])?;
        let k = env.call_method(&ks, "getKey", "(Ljava/lang/String;[C)Ljava/security/Key;", &[(&alias).into(), (&JObject::null()).into()])?.l()?;
        if !k.is_null() {
            return Ok(k);
        }
        let spec = "android/security/keystore/KeyGenParameterSpec$Builder";
        let b = env.new_object(spec, "(Ljava/lang/String;I)V", &[(&alias).into(), JValue::Int(ENCRYPT | DECRYPT)])?;
        for (m, v) in [("setBlockModes", "GCM"), ("setEncryptionPaddings", "NoPadding")] {
            let v = env.new_string(v)?;
            let a = env.new_object_array(1, "java/lang/String", &v)?;
            env.call_method(&b, m, format!("([Ljava/lang/String;)L{spec};"), &[(&a).into()])?;
        }
        env.call_method(&b, "setKeySize", format!("(I)L{spec};"), &[JValue::Int(256)])?;
        let spec = env.call_method(&b, "build", "()Landroid/security/keystore/KeyGenParameterSpec;", &[])?.l()?;
        let aes = env.new_string("AES")?;
        let g = env.call_static_method("javax/crypto/KeyGenerator", "getInstance", "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;", &[(&aes).into(), (&provider).into()])?.l()?;
        env.call_method(&g, "init", "(Ljava/security/spec/AlgorithmParameterSpec;)V", &[(&spec).into()])?;
        env.call_method(&g, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?.l()
    }

    fn cipher<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let name = env.new_string("AES/GCM/NoPadding")?;
        env.call_static_method("javax/crypto/Cipher", "getInstance", "(Ljava/lang/String;)Ljavax/crypto/Cipher;", &[(&name).into()])?.l()
    }

    pub fn seal(b: &[u8]) -> Option<Vec<u8>> {
        with(|env| {
            let (k, c) = (key(env)?, cipher(env)?);
            env.call_method(&c, "init", "(ILjava/security/Key;)V", &[JValue::Int(ENCRYPT), (&k).into()])?;
            let iv: JByteArray = env.call_method(&c, "getIV", "()[B", &[])?.l()?.into();
            let plain = env.byte_array_from_slice(b)?;
            let ct: JByteArray = env.call_method(&c, "doFinal", "([B)[B", &[(&plain).into()])?.l()?.into();
            let mut out = env.convert_byte_array(&iv)?;
            out.extend(env.convert_byte_array(&ct)?);
            Ok(out)
        })
    }

    pub fn open(b: &[u8]) -> Option<Vec<u8>> {
        let (iv, ct) = b.split_at_checked(12)?;
        with(|env| {
            let (k, c) = (key(env)?, cipher(env)?);
            let iv = env.byte_array_from_slice(iv)?;
            let spec = env.new_object("javax/crypto/spec/GCMParameterSpec", "(I[B)V", &[JValue::Int(128), (&iv).into()])?;
            env.call_method(&c, "init", "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V", &[JValue::Int(DECRYPT), (&k).into(), (&spec).into()])?;
            let ct = env.byte_array_from_slice(ct)?;
            let p: JByteArray = env.call_method(&c, "doFinal", "([B)[B", &[(&ct).into()])?.l()?.into();
            env.convert_byte_array(&p)
        })
    }
}

/// A desktop debug build is only for working on the screens
#[cfg(not(target_os = "android"))]
mod imp {
    pub fn seal(b: &[u8]) -> Option<Vec<u8>> {
        (cfg!(debug_assertions) && cfg!(desktop)).then(|| b.to_vec())
    }

    pub fn open(b: &[u8]) -> Option<Vec<u8>> {
        seal(b)
    }
}

#[cfg(target_os = "android")]
pub(crate) use imp::with;
pub use imp::{open, seal};

/// KeyguardManager.isDeviceSecure
#[cfg(target_os = "android")]
pub fn has_lock() -> Option<bool> {
    use jni::objects::JObject;
    with(|env| {
        let ctx = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        let name = env.new_string("keyguard")?;
        let m = env.call_method(&ctx, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?.l()?;
        env.call_method(&m, "isDeviceSecure", "()Z", &[])?.z()
    })
}

#[cfg(not(target_os = "android"))]
pub fn has_lock() -> Option<bool> {
    None
}
