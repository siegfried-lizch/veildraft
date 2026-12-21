package org.veildraft.mobile;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import java.io.File;
import java.io.FileOutputStream;
import java.security.KeyStore;
import java.security.SecureRandom;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Device-bound wrapping key. Call on a worker thread, wipe the result after vd_call. */
public final class DeviceSecret {
    private static final String ALIAS = "org.veildraft.mobile.wrap.v1";
    private DeviceSecret() {}

    public static synchronized byte[] load(Context context) throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        AtomicFile sealed = new AtomicFile(new File(context.getNoBackupFilesDir(), "device.sealed"));
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        if (sealed.getBaseFile().exists()) {
            byte[] data = sealed.readFully();
            if (data.length != 60) throw new java.io.IOException("Invalid key envelope");
            cipher.init(Cipher.DECRYPT_MODE, store.getKey(ALIAS, null),
                    new GCMParameterSpec(128, data, 0, 12));
            return cipher.doFinal(data, 12, data.length - 12);
        }
        SecretKey wrapping;
        if (store.containsAlias(ALIAS)) {
            wrapping = (SecretKey) store.getKey(ALIAS, null);
        } else {
            KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
            generator.init(new KeyGenParameterSpec.Builder(ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                    .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
            wrapping = generator.generateKey();
        }
        cipher.init(Cipher.ENCRYPT_MODE, wrapping);
        byte[] key = new byte[32];
        try {
            new SecureRandom().nextBytes(key);
            FileOutputStream out = sealed.startWrite();
            try {
                out.write(cipher.getIV());
                out.write(cipher.doFinal(key));
                sealed.finishWrite(out);
            } catch (Exception e) {
                sealed.failWrite(out);
                throw e;
            }
            if (!sealed.getBaseFile().isFile()) throw new java.io.IOException("Key not saved");
            return key;
        } catch (Exception e) {
            Arrays.fill(key, (byte) 0);
            throw e;
        }
    }
}
