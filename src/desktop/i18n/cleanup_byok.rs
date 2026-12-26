//! Modes › Processing rows for the fork's direct OpenRouter/Qwen cleanup
//! rewrite using the owner's own key.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish,
/// Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Cleanup provider", ["Dostawca czyszczenia", "清理提供商", "クリーンアップのプロバイダー", "Bereinigungsanbieter", "Proveedor de limpieza", "Постачальник очищення"]),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", ["Gdzie działa przepisywanie. OpenRouter używa klucza zapisanego w Zdalnym dyktowaniu.", "改写运行的位置。OpenRouter 使用在远程听写中保存的密钥。", "書き換えの実行先です。OpenRouter はリモート音声入力で保存したキーを使います。", "Wo die Umformulierung läuft. OpenRouter nutzt den unter Remote-Diktat gespeicherten Schlüssel.", "Dónde se ejecuta la reescritura. OpenRouter usa la clave guardada en Dictado remoto.", "Де виконується переписування. OpenRouter використовує ключ, збережений у Віддаленому диктуванні."]),
    ("Cleanup model", ["Model czyszczenia", "清理模型", "クリーンアップモデル", "Bereinigungsmodell", "Modelo de limpieza", "Модель очищення"]),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", ["Identyfikator modelu OpenRouter, na przykład qwen/qwen3.8-flash", "OpenRouter 模型 ID，例如 qwen/qwen3.8-flash", "OpenRouter のモデル ID（例: qwen/qwen3.8-flash）", "OpenRouter-Modell-ID, zum Beispiel qwen/qwen3.8-flash", "ID del modelo de OpenRouter, por ejemplo qwen/qwen3.8-flash", "Ідентифікатор моделі OpenRouter, наприклад qwen/qwen3.8-flash"]),
    ("Rewrite with your cleanup model", ["Przepisuj z użyciem własnego modelu czyszczenia", "用你的清理模型改写", "クリーンアップモデルで書き換え", "Mit deinem Bereinigungsmodell umformulieren", "Reescribir con tu modelo de limpieza", "Переписувати вашою моделлю очищення"]),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", ["Wysyła transkrypcję do OpenRouter z kluczem zapisanym w Zdalnym dyktowaniu.", "使用在远程听写中保存的密钥将转录发送到 OpenRouter。", "リモート音声入力で保存したキーで文字起こしを OpenRouter に送信します。", "Sendet das Transkript mit dem unter Remote-Diktat gespeicherten Schlüssel an OpenRouter.", "Envía la transcripción a OpenRouter con la clave guardada en Dictado remoto.", "Надсилає транскрипцію до OpenRouter із ключем, збереженим у Віддаленому диктуванні."]),
    ("Describe how your cleanup model should rewrite your dictation…", ["Opisz, jak Twój model czyszczenia ma przepisywać Twoje dyktowanie…", "描述你的清理模型应如何改写你的听写…", "クリーンアップモデルが音声入力のテキストをどのように書き換えるか説明してください…", "Beschreibe, wie dein Bereinigungsmodell dein Diktat umformulieren soll…", "Describe cómo tu modelo de limpieza debe reescribir tu dictado…", "Опишіть, як ваша модель очищення має переписувати ваше диктування…"]),
    ("Where the rewrite runs. Bailian uses the key saved in Remote dictation.", ["Gdzie działa przepisywanie. Bailian używa klucza zapisanego w Zdalnym dyktowaniu.", "改写运行的位置。百炼使用在远程听写中保存的密钥。", "書き換えの実行先です。Bailian はリモート音声入力で保存したキーを使います。", "Wo die Umformulierung läuft. Bailian nutzt den unter Remote-Diktat gespeicherten Schlüssel.", "Dónde se ejecuta la reescritura. Bailian usa la clave guardada en Dictado remoto.", "Де виконується переписування. Bailian використовує ключ, збережений у Віддаленому диктуванні."]),
    ("Bailian model ID, for example qwen3.8-flash", ["Identyfikator modelu Bailian, na przykład qwen3.8-flash", "百炼模型 ID，例如 qwen3.8-flash", "Bailian のモデル ID（例: qwen3.8-flash）", "Bailian-Modell-ID, zum Beispiel qwen3.8-flash", "ID del modelo de Bailian, por ejemplo qwen3.8-flash", "Ідентифікатор моделі Bailian, наприклад qwen3.8-flash"]),
    ("Sends the transcript to Bailian with the key saved in Remote dictation.", ["Wysyła transkrypcję do Bailian z kluczem zapisanym w Zdalnym dyktowaniu.", "使用在远程听写中保存的密钥将转录发送到百炼。", "リモート音声入力で保存したキーで文字起こしを Bailian に送信します。", "Sendet das Transkript mit dem unter Remote-Diktat gespeicherten Schlüssel an Bailian.", "Envía la transcripción a Bailian con la clave guardada en Dictado remoto.", "Надсилає транскрипцію до Bailian із ключем, збереженим у Віддаленому диктуванні."]),
];

#[rustfmt::skip]
pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Cleanup provider", "Fournisseur de nettoyage"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Où s'exécute la réécriture. OpenRouter utilise la clé enregistrée dans Dictée à distance."),
    ("Cleanup model", "Modèle de nettoyage"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "ID du modèle OpenRouter, par exemple qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Réécrire avec votre modèle de nettoyage"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Envoie la transcription à OpenRouter avec la clé enregistrée dans Dictée à distance."),
    ("Describe how your cleanup model should rewrite your dictation…", "Décrivez comment votre modèle de nettoyage doit réécrire votre dictée…"),
];

#[rustfmt::skip]
pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Cleanup provider", "Provedor de limpeza"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Onde a reescrita é executada. O OpenRouter usa a chave salva em Ditado remoto."),
    ("Cleanup model", "Modelo de limpeza"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "ID do modelo OpenRouter, por exemplo qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Reescrever com seu modelo de limpeza"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Envia a transcrição ao OpenRouter com a chave salva em Ditado remoto."),
    ("Describe how your cleanup model should rewrite your dictation…", "Descreva como seu modelo de limpeza deve reescrever seu ditado…"),
];

#[rustfmt::skip]
pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Cleanup provider", "Поставщик очистки"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Где выполняется переписывание. OpenRouter использует ключ, сохранённый в разделе «Удалённая диктовка»."),
    ("Cleanup model", "Модель очистки"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "ID модели OpenRouter, например qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Переписывать вашей моделью очистки"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Отправляет расшифровку в OpenRouter с ключом, сохранённым в «Удалённой диктовке»."),
    ("Describe how your cleanup model should rewrite your dictation…", "Опишите, как ваша модель очистки должна переписывать вашу диктовку…"),
];

#[rustfmt::skip]
pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Cleanup provider", "Tisztítási szolgáltató"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Ahol az átfogalmazás fut. Az OpenRouter a Távoli diktálásban mentett kulcsot használja."),
    ("Cleanup model", "Tisztítási modell"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "OpenRouter modellazonosító, például qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Átfogalmazás a saját tisztítási modellel"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Elküldi az átiratot az OpenRouternek a Távoli diktálásban mentett kulccsal."),
    ("Describe how your cleanup model should rewrite your dictation…", "Írja le, hogyan kell a tisztítási modellnek átfogalmaznia a diktálását…"),
];

#[rustfmt::skip]
pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Cleanup provider", "Temizleme sağlayıcısı"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Yeniden yazmanın çalıştığı yer. OpenRouter, Uzak dikte bölümünde kayıtlı anahtarı kullanır."),
    ("Cleanup model", "Temizleme modeli"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "OpenRouter model kimliği, örneğin qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Kendi temizleme modelinizle yeniden yazın"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Transkripti, Uzak dikte bölümünde kayıtlı anahtarla OpenRouter'a gönderir."),
    ("Describe how your cleanup model should rewrite your dictation…", "Temizleme modelinizin diktenizi nasıl yeniden yazacağını açıklayın…"),
];

#[rustfmt::skip]
pub(super) const ITALIAN: &[(&str, &str)] = &[
    ("Cleanup provider", "Fornitore di pulizia"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Dove viene eseguita la riscrittura. OpenRouter usa la chiave salvata in Dettatura remota."),
    ("Cleanup model", "Modello di pulizia"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "ID del modello OpenRouter, ad esempio qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Riscrivi con il tuo modello di pulizia"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Invia la trascrizione a OpenRouter con la chiave salvata in Dettatura remota."),
    ("Describe how your cleanup model should rewrite your dictation…", "Descrivi come il tuo modello di pulizia deve riscrivere la tua dettatura…"),
];

#[rustfmt::skip]
pub(super) const DUTCH: &[(&str, &str)] = &[
    ("Cleanup provider", "Opschoningsprovider"),
    ("Where the rewrite runs. OpenRouter uses the key saved in Remote dictation.", "Waar het herschrijven draait. OpenRouter gebruikt de sleutel die is opgeslagen in Remote dictatie."),
    ("Cleanup model", "Opschoningsmodel"),
    ("OpenRouter model ID, for example qwen/qwen3.8-flash", "OpenRouter-model-ID, bijvoorbeeld qwen/qwen3.8-flash"),
    ("Rewrite with your cleanup model", "Herschrijf met je opschoningsmodel"),
    ("Sends the transcript to OpenRouter with the key saved in Remote dictation.", "Stuurt het transcript met de sleutel uit Remote dictatie naar OpenRouter."),
    ("Describe how your cleanup model should rewrite your dictation…", "Beschrijf hoe je opschoningsmodel je dictaat moet herschrijven…"),
];
