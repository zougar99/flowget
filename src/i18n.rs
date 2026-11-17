//! Translations for the FlowGet window.
//!
//! The app is used in French, in Moroccan Arabic (Darija) and in Arabic. The
//! language is chosen in Preferences and stored in `Prefs::locale`. Arabic and
//! Darija are right-to-left: [`Locale::rtl`] tells the UI to mirror the text
//! direction, and [`Locale::display`] wraps the translated text with the
//! Unicode right-to-left mark so mixed strings (a label + a number) stay in
//! the right order.
//!
//! English is the fallback of every missing key, so adding a language never
//! breaks the window.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Locale {
    #[default]
    En,
    Fr,
    /// Moroccan Arabic, written in Latin characters (the way users type it).
    Darija,
    /// Arabic, written in Arabic script (right to left).
    Ar,
}

impl Locale {
    pub const ALL: [Locale; 4] = [Locale::En, Locale::Fr, Locale::Darija, Locale::Ar];

    pub fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Fr => "fr",
            Locale::Darija => "darija",
            Locale::Ar => "ar",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::Fr => "Français",
            Locale::Darija => "Darija",
            Locale::Ar => "العربية",
        }
    }

    /// Arabic script is right to left. Darija in Latin characters is left to
    /// right but still wraps with RLM where the user prefers it.
    pub fn rtl(self) -> bool {
        matches!(self, Locale::Ar | Locale::Darija)
    }

    /// Translate a key. Missing keys fall back to English.
    pub fn tr<'a>(self, key: &'a str) -> &'a str {
        match (self, key) {
            // ---- French -------------------------------------------------
            (Locale::Fr, "downloads") => "Téléchargements",
            (Locale::Fr, "add_url") => "Ajouter un lien",
            (Locale::Fr, "file_name") => "Nom du fichier",
            (Locale::Fr, "folder") => "Dossier",
            (Locale::Fr, "status") => "État",
            (Locale::Fr, "size") => "Taille",
            (Locale::Fr, "speed") => "Vitesse",
            (Locale::Fr, "progress") => "Progression",
            (Locale::Fr, "time_left") => "Temps restant",
            (Locale::Fr, "pause") => "Pause",
            (Locale::Fr, "resume") => "Reprendre",
            (Locale::Fr, "remove") => "Supprimer",
            (Locale::Fr, "open_folder") => "Ouvrir le dossier",
            (Locale::Fr, "preferences") => "Préférences",
            (Locale::Fr, "browser_integration") => "Intégration navigateur",
            (Locale::Fr, "language") => "Langue",
            (Locale::Fr, "theme") => "Thème",
            (Locale::Fr, "settings") => "Paramètres",
            (Locale::Fr, "save") => "Enregistrer",
            (Locale::Fr, "cancel") => "Annuler",
            (Locale::Fr, "close") => "Fermer",
            (Locale::Fr, "search") => "Rechercher",
            (Locale::Fr, "categories") => "Catégories",
            (Locale::Fr, "queue") => "File d'attente",
            (Locale::Fr, "scheduler") => "Planificateur",
            (Locale::Fr, "grabber") => "Récupérateur de page",
            (Locale::Fr, "media_sniffer") => "Détecteur de média",
            (Locale::Fr, "complete") => "Terminé",
            (Locale::Fr, "downloading") => "Téléchargement",
            (Locale::Fr, "queued") => "En attente",
            (Locale::Fr, "paused") => "En pause",
            (Locale::Fr, "error") => "Erreur",
            (Locale::Fr, "start") => "Démarrer",
            (Locale::Fr, "stop") => "Arrêter",
            (Locale::Fr, "yes") => "Oui",
            (Locale::Fr, "no") => "Non",
            (Locale::Fr, "ok") => "OK",
            (Locale::Fr, "add") => "Ajouter",
            (Locale::Fr, "mirrors") => "Miroirs",
            (Locale::Fr, "proxy") => "Proxy",
            (Locale::Fr, "notifications") => "Notifications",
            (Locale::Fr, "speed_limit") => "Limite de vitesse",

            // ---- Darija (Latin script) ----------------------------------
            (Locale::Darija, "downloads") => "Téléchargements",
            (Locale::Darija, "add_url") => "Zid lien",
            (Locale::Darija, "file_name") => "Isem dyal l-file",
            (Locale::Darija, "folder") => "Dossier",
            (Locale::Darija, "status") => "L-7ala",
            (Locale::Darija, "size") => "L-7ajm",
            (Locale::Darija, "speed") => "Sour3a",
            (Locale::Darija, "progress") => "Tqdem",
            (Locale::Darija, "time_left") => "L-weqt li bqi",
            (Locale::Darija, "pause") => "Waqfo",
            (Locale::Darija, "resume") => "Kml",
            (Locale::Darija, "remove") => "7id",
            (Locale::Darija, "open_folder") => "Fte7 dossier",
            (Locale::Darija, "preferences") => "L-7iyarat",
            (Locale::Darija, "browser_integration") => "L-rabet m3a l-browser",
            (Locale::Darija, "language") => "L-lougha",
            (Locale::Darija, "theme") => "L-loun",
            (Locale::Darija, "settings") => "L-7iyarat",
            (Locale::Darija, "save") => "7fed",
            (Locale::Darija, "cancel") => "Lgha",
            (Locale::Darija, "close") => "Sdel",
            (Locale::Darija, "search") => "Qelleb",
            (Locale::Darija, "categories") => "L-tasnifat",
            (Locale::Darija, "queue") => "L-list",
            (Locale::Darija, "scheduler") => "L-jadwal",
            (Locale::Darija, "grabber") => "Jme3 dyal s-saf7a",
            (Locale::Darija, "media_sniffer") => "L-medya",
            (Locale::Darija, "complete") => "Kml",
            (Locale::Darija, "downloading") => "Kay-tnzzel",
            (Locale::Darija, "queued") => "Kay-tsenna",
            (Locale::Darija, "paused") => "Mwaqof",
            (Locale::Darija, "error") => "Khatar",
            (Locale::Darija, "start") => "Bda",
            (Locale::Darija, "stop") => "Waqfo",
            (Locale::Darija, "yes") => "Eh",
            (Locale::Darija, "no") => "La",
            (Locale::Darija, "ok") => "OK",
            (Locale::Darija, "add") => "Zid",
            (Locale::Darija, "mirrors") => "L-mirrors",
            (Locale::Darija, "proxy") => "Proxy",
            (Locale::Darija, "notifications") => "L-i3lanat",
            (Locale::Darija, "speed_limit") => "7ed s-sour3a",

            // ---- Arabic (RTL) -------------------------------------------
            (Locale::Ar, "downloads") => "التنزيلات",
            (Locale::Ar, "add_url") => "إضافة رابط",
            (Locale::Ar, "file_name") => "اسم الملف",
            (Locale::Ar, "folder") => "المجلد",
            (Locale::Ar, "status") => "الحالة",
            (Locale::Ar, "size") => "الحجم",
            (Locale::Ar, "speed") => "السرعة",
            (Locale::Ar, "progress") => "التقدم",
            (Locale::Ar, "time_left") => "الوقت المتبقي",
            (Locale::Ar, "pause") => "إيقاف مؤقت",
            (Locale::Ar, "resume") => "استئناف",
            (Locale::Ar, "remove") => "حذف",
            (Locale::Ar, "open_folder") => "فتح المجلد",
            (Locale::Ar, "preferences") => "التفضيلات",
            (Locale::Ar, "browser_integration") => "دمج المتصفح",
            (Locale::Ar, "language") => "اللغة",
            (Locale::Ar, "theme") => "المظهر",
            (Locale::Ar, "settings") => "الإعدادات",
            (Locale::Ar, "save") => "حفظ",
            (Locale::Ar, "cancel") => "إلغاء",
            (Locale::Ar, "close") => "إغلاق",
            (Locale::Ar, "search") => "بحث",
            (Locale::Ar, "categories") => "الفئات",
            (Locale::Ar, "queue") => "قائمة الانتظار",
            (Locale::Ar, "scheduler") => "المجدول",
            (Locale::Ar, "grabber") => "جابر الصفحة",
            (Locale::Ar, "media_sniffer") => "كاشف الوسائط",
            (Locale::Ar, "complete") => "مكتمل",
            (Locale::Ar, "downloading") => "جاري التنزيل",
            (Locale::Ar, "queued") => "في الانتظار",
            (Locale::Ar, "paused") => "متوقف",
            (Locale::Ar, "error") => "خطأ",
            (Locale::Ar, "start") => "بدأ",
            (Locale::Ar, "stop") => "إيقاف",
            (Locale::Ar, "yes") => "نعم",
            (Locale::Ar, "no") => "لا",
            (Locale::Ar, "ok") => "حسنا",
            (Locale::Ar, "add") => "إضافة",
            (Locale::Ar, "mirrors") => "المرايا",
            (Locale::Ar, "proxy") => "الوكيل",
            (Locale::Ar, "notifications") => "الإشعارات",
            (Locale::Ar, "speed_limit") => "حد السرعة",

            // ---- English (fallback) ------------------------------------
            (_, "downloads") => "Downloads",
            (_, "add_url") => "Add URL",
            (_, "file_name") => "File name",
            (_, "folder") => "Folder",
            (_, "status") => "Status",
            (_, "size") => "Size",
            (_, "speed") => "Speed",
            (_, "progress") => "Progress",
            (_, "time_left") => "Time left",
            (_, "pause") => "Pause",
            (_, "resume") => "Resume",
            (_, "remove") => "Remove",
            (_, "open_folder") => "Open folder",
            (_, "preferences") => "Preferences",
            (_, "browser_integration") => "Browser integration",
            (_, "language") => "Language",
            (_, "theme") => "Theme",
            (_, "settings") => "Settings",
            (_, "save") => "Save",
            (_, "cancel") => "Cancel",
            (_, "close") => "Close",
            (_, "search") => "Search",
            (_, "categories") => "Categories",
            (_, "queue") => "Queue",
            (_, "scheduler") => "Scheduler",
            (_, "grabber") => "Page grabber",
            (_, "media_sniffer") => "Media sniffer",
            (_, "complete") => "Complete",
            (_, "downloading") => "Downloading",
            (_, "queued") => "Queued",
            (_, "paused") => "Paused",
            (_, "error") => "Error",
            (_, "start") => "Start",
            (_, "stop") => "Stop",
            (_, "yes") => "Yes",
            (_, "no") => "No",
            (_, "ok") => "OK",
            (_, "add") => "Add",
            (_, "mirrors") => "Mirrors",
            (_, "proxy") => "Proxy",
            (_, "notifications") => "Notifications",
            (_, "speed_limit") => "Speed limit",
            (_, _) => key,
        }
    }

    /// The translated text, ready to draw. For right-to-left locales the
    /// Unicode right-to-left mark is added so egui keeps the order of mixed
    /// strings (a translated label followed by a number, for example).
    pub fn display(self, key: &str) -> String {
        let text = self.tr(key);
        if self == Locale::Ar {
            format!("\u{200F}{text}\u{200F}")
        } else {
            text.to_string()
        }
    }
}

/// Convenience: translate with a locale read from preferences.
pub fn tr(locale: Locale, key: &str) -> String {
    locale.display(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_translates_the_core_keys() {
        for locale in Locale::ALL {
            assert!(!locale.tr("downloads").is_empty());
            assert!(!locale.tr("pause").is_empty());
            assert_ne!(locale.tr("missing_key"), "");
        }
    }

    #[test]
    fn arabic_is_right_to_left() {
        assert!(Locale::Ar.rtl());
        assert!(Locale::Darija.rtl());
        assert!(!Locale::En.rtl());
        assert!(!Locale::Fr.rtl());
        assert!(Locale::Ar.display("status").contains('\u{200F}'));
        assert!(!Locale::En.display("status").contains('\u{200F}'));
    }

    #[test]
    fn languages_have_codes_and_names() {
        assert_eq!(Locale::Fr.code(), "fr");
        assert_eq!(Locale::Ar.code(), "ar");
        assert_eq!(Locale::Darija.name(), "Darija");
    }
}
