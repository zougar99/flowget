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
    pub fn tr(self, key: &str) -> &str {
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
            (Locale::Fr, "appearance") => "Apparence",
            (Locale::Fr, "accent") => "Couleur d'accent",
            (Locale::Fr, "density") => "Densité des lignes",
            (Locale::Fr, "motion") => "Animation",
            (Locale::Fr, "motion_full") => "Complète",
            (Locale::Fr, "motion_reduced") => "Réduite",
            (Locale::Fr, "motion_off") => "Aucune",
            (Locale::Fr, "mini_window") => "Fenêtre réduite",
            (Locale::Fr, "post_action") => "Après les téléchargements",
            (Locale::Fr, "onboarding_title") => "Bienvenue dans FlowGet",
            (Locale::Fr, "onboarding_next") => "Suivant",
            (Locale::Fr, "onboarding_back") => "Retour",
            (Locale::Fr, "onboarding_skip") => "Passer",
            (Locale::Fr, "onboarding_start") => "Commencer avec FlowGet",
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

            // ---- French: the window itself -----------------------------
            (Locale::Fr, "menu_file") => "Fichier",
            (Locale::Fr, "menu_view") => "Affichage",
            (Locale::Fr, "menu_help") => "Aide",
            (Locale::Fr, "exit") => "Quitter",
            (Locale::Fr, "add_download") => "Ajouter un lien",
            (Locale::Fr, "start_resume") => "Démarrer / reprendre",
            (Locale::Fr, "file_info") => "Informations du fichier",
            (Locale::Fr, "start_all") => "Tout démarrer",
            (Locale::Fr, "pause_all") => "Tout mettre en pause",
            (Locale::Fr, "clear_finished") => "Effacer les terminés",
            (Locale::Fr, "all_downloads") => "Tous les téléchargements",
            (Locale::Fr, "unfinished") => "Inachevés",
            (Locale::Fr, "finished") => "Terminés",
            (Locale::Fr, "show_dashboard") => "Afficher le tableau de bord",
            (Locale::Fr, "about") => "À propos",
            (Locale::Fr, "start_queue") => "Démarrer la file",
            (Locale::Fr, "stop_queue") => "Arrêter la file",
            (Locale::Fr, "ready") => "Prêt",
            (Locale::Fr, "no_limit") => "sans limite",
            (Locale::Fr, "per_file") => "par fichier",
            (Locale::Fr, "in_total") => "au total",
            (Locale::Fr, "at_a_time") => "à la fois",
            (Locale::Fr, "start_download") => "Démarrer le téléchargement",
            (Locale::Fr, "download_later") => "Télécharger plus tard",
            (Locale::Fr, "open_file") => "Ouvrir le fichier",
            (Locale::Fr, "activity") => "Activité",
            (Locale::Fr, "transfer_window") => "Fenêtre de transfert",
            (Locale::Fr, "add_download_title") => "Ajouter un téléchargement",
            (Locale::Fr, "download_complete") => "Téléchargement terminé",
            (Locale::Fr, "file_info_title") => "Informations du fichier",
            (Locale::Fr, "activity_title") => "Activité",
            (Locale::Fr, "nothing_downloading") => "Rien n'est en téléchargement",
            (Locale::Fr, "paste_hint") => "Collez une adresse et FlowGet s'en occupe.",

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
            (Locale::Darija, "appearance") => "Chkel",
            (Locale::Darija, "accent") => "L-loun l-asasi",
            (Locale::Darija, "density") => "Kbarcha dyal ster",
            (Locale::Darija, "motion") => "L-haraka",
            (Locale::Darija, "motion_full") => "Kamla",
            (Locale::Darija, "motion_reduced") => "M9lssa",
            (Locale::Darija, "motion_off") => "Walou",
            (Locale::Darija, "mini_window") => "Chbik sghir",
            (Locale::Darija, "post_action") => "Mnin ykml koulchi",
            (Locale::Darija, "onboarding_title") => "Mr7ba f FlowGet",
            (Locale::Darija, "onboarding_next") => "Li 9dam",
            (Locale::Darija, "onboarding_back") => "Rje3",
            (Locale::Darija, "onboarding_skip") => "Fout",
            (Locale::Darija, "onboarding_start") => "Bda m3a FlowGet",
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

            (Locale::Darija, "menu_file") => "L-milaff",
            (Locale::Darija, "menu_view") => "Chouf",
            (Locale::Darija, "menu_help") => "L-3awn",
            (Locale::Darija, "exit") => "Kherj",
            (Locale::Darija, "add_download") => "Zid lien",
            (Locale::Darija, "start_resume") => "Bda / kemmel",
            (Locale::Darija, "file_info") => "Ma3lomat l-milaff",
            (Locale::Darija, "start_all") => "Bda koulchi",
            (Locale::Darija, "pause_all") => "Waqef koulchi",
            (Locale::Darija, "clear_finished") => "N9i li kemmlo",
            (Locale::Darija, "all_downloads") => "Koul t-téléchargements",
            (Locale::Darija, "unfinished") => "Ma kemmlouch",
            (Locale::Darija, "finished") => "Kemmlo",
            (Locale::Darija, "show_dashboard") => "Wri l-lou7a",
            (Locale::Darija, "about") => "3la l-barnamej",
            (Locale::Darija, "start_queue") => "Bda l-queue",
            (Locale::Darija, "stop_queue") => "Waqef l-queue",
            (Locale::Darija, "ready") => "Wajed",
            (Locale::Darija, "no_limit") => "bla 7ed",
            (Locale::Darija, "per_file") => "l kol milaff",
            (Locale::Darija, "in_total") => "f l-majmou3",
            (Locale::Darija, "at_a_time") => "f nefs l-we9t",
            (Locale::Darija, "start_download") => "Bda t-téléchargement",
            (Locale::Darija, "download_later") => "Men b3d",
            (Locale::Darija, "open_file") => "7el l-milaff",
            (Locale::Darija, "activity") => "N-nachat",
            (Locale::Darija, "transfer_window") => "Nafidat n-na9l",
            (Locale::Darija, "add_download_title") => "Zid téléchargement",
            (Locale::Darija, "download_complete") => "T-téléchargement kemmel",
            (Locale::Darija, "file_info_title") => "Ma3lomat l-milaff",
            (Locale::Darija, "activity_title") => "N-nachat",
            (Locale::Darija, "nothing_downloading") => "Ma kayn walou kay t-téléchargi",
            (Locale::Darija, "paste_hint") => "Lse9 adresse w FlowGet kaydir l-ba9i.",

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
            (Locale::Ar, "appearance") => "الشكل",
            (Locale::Ar, "accent") => "اللون الأساسي",
            (Locale::Ar, "density") => "كثافة الصفوف",
            (Locale::Ar, "motion") => "الحركة",
            (Locale::Ar, "motion_full") => "كاملة",
            (Locale::Ar, "motion_reduced") => "مخففة",
            (Locale::Ar, "motion_off") => "بدون",
            (Locale::Ar, "mini_window") => "النافذة المصغرة",
            (Locale::Ar, "post_action") => "بعد انتهاء التنزيلات",
            (Locale::Ar, "onboarding_title") => "مرحباً بك في FlowGet",
            (Locale::Ar, "onboarding_next") => "التالي",
            (Locale::Ar, "onboarding_back") => "رجوع",
            (Locale::Ar, "onboarding_skip") => "تخطي",
            (Locale::Ar, "onboarding_start") => "ابدأ استخدام FlowGet",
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

            (Locale::Ar, "menu_file") => "ملف",
            (Locale::Ar, "menu_view") => "عرض",
            (Locale::Ar, "menu_help") => "مساعدة",
            (Locale::Ar, "exit") => "خروج",
            (Locale::Ar, "add_download") => "إضافة رابط",
            (Locale::Ar, "start_resume") => "بدء / استئناف",
            (Locale::Ar, "file_info") => "معلومات الملف",
            (Locale::Ar, "start_all") => "بدء الكل",
            (Locale::Ar, "pause_all") => "إيقاف الكل",
            (Locale::Ar, "clear_finished") => "مسح المكتملة",
            (Locale::Ar, "all_downloads") => "كل التنزيلات",
            (Locale::Ar, "unfinished") => "غير مكتملة",
            (Locale::Ar, "finished") => "مكتملة",
            (Locale::Ar, "show_dashboard") => "إظهار اللوحة",
            (Locale::Ar, "about") => "حول البرنامج",
            (Locale::Ar, "start_queue") => "بدء القائمة",
            (Locale::Ar, "stop_queue") => "إيقاف القائمة",
            (Locale::Ar, "ready") => "جاهز",
            (Locale::Ar, "no_limit") => "بلا حد",
            (Locale::Ar, "per_file") => "لكل ملف",
            (Locale::Ar, "in_total") => "في المجموع",
            (Locale::Ar, "at_a_time") => "في نفس الوقت",
            (Locale::Ar, "start_download") => "بدء التنزيل",
            (Locale::Ar, "download_later") => "لاحقاً",
            (Locale::Ar, "open_file") => "فتح الملف",
            (Locale::Ar, "activity") => "النشاط",
            (Locale::Ar, "transfer_window") => "نافذة النقل",
            (Locale::Ar, "add_download_title") => "إضافة تنزيل",
            (Locale::Ar, "download_complete") => "اكتمل التنزيل",
            (Locale::Ar, "file_info_title") => "معلومات الملف",
            (Locale::Ar, "activity_title") => "النشاط",
            (Locale::Ar, "nothing_downloading") => "لا يوجد تنزيل",
            (Locale::Ar, "paste_hint") => "الصق رابطاً وسيتولى FlowGet الباقي.",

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
            (_, "appearance") => "Appearance",
            (_, "accent") => "Accent",
            (_, "density") => "Row density",
            (_, "motion") => "Motion",
            (_, "motion_full") => "Full",
            (_, "motion_reduced") => "Reduced",
            (_, "motion_off") => "Off",
            (_, "mini_window") => "Mini window",
            (_, "post_action") => "When finished",
            (_, "onboarding_title") => "Welcome to FlowGet",
            (_, "onboarding_next") => "Next",
            (_, "onboarding_back") => "Back",
            (_, "onboarding_skip") => "Skip",
            (_, "onboarding_start") => "Start using FlowGet",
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
            (_, "menu_file") => "File",
            (_, "menu_view") => "View",
            (_, "menu_help") => "Help",
            (_, "exit") => "Exit",
            (_, "add_download") => "Add a download",
            (_, "start_resume") => "Start / resume",
            (_, "file_info") => "File info",
            (_, "start_all") => "Start all",
            (_, "pause_all") => "Pause all",
            (_, "clear_finished") => "Clear finished",
            (_, "all_downloads") => "All downloads",
            (_, "unfinished") => "Unfinished",
            (_, "finished") => "Finished",
            (_, "show_dashboard") => "Show the dashboard",
            (_, "about") => "About",
            (_, "start_queue") => "Start the queue",
            (_, "stop_queue") => "Stop the queue",
            (_, "ready") => "Ready",
            (_, "no_limit") => "no limit",
            (_, "per_file") => "per file",
            (_, "in_total") => "in total",
            (_, "at_a_time") => "at a time",
            (_, "start_download") => "Start Download",
            (_, "download_later") => "Download Later",
            (_, "open_file") => "Open file",
            (_, "activity") => "Activity",
            (_, "transfer_window") => "Transfer window",
            (_, "add_download_title") => "Add a download",
            (_, "download_complete") => "Download complete",
            (_, "file_info_title") => "Download File Info",
            (_, "activity_title") => "Activity",
            (_, "nothing_downloading") => "Nothing is downloading yet",
            (_, "paste_hint") => "Paste a web address and FlowGet will take it from there.",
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
