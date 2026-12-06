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
            // ---- the browser page (the strings moved out of app.rs) ----
            (Locale::Fr, "browser_auto_capture") => "Capture automatique des téléchargements",
            (Locale::Darija, "browser_auto_capture") => "Khedma automatique dial t-tnzil",
            (Locale::Ar, "browser_auto_capture") => "الالتقاط التلقائي للتنزيلات",
            (_, "browser_auto_capture") => "Automatic download capture",
            (Locale::Fr, "browser_show_notifications") => "Afficher les notifications",
            (Locale::Darija, "browser_show_notifications") => "Wri l-notifications",
            (Locale::Ar, "browser_show_notifications") => "إظهار الإشعارات",
            (_, "browser_show_notifications") => "Show notifications",
            (Locale::Fr, "browser_capture_media") => "Capturer les flux média",
            (Locale::Darija, "browser_capture_media") => "Khoud l-flux dial l-media",
            (Locale::Ar, "browser_capture_media") => "التقاط وسائط البث",
            (_, "browser_capture_media") => "Capture media streams",
            (Locale::Fr, "browser_video_button") => "Bouton vidéo",
            (Locale::Darija, "browser_video_button") => "Bouton dial l-vidéo",
            (Locale::Ar, "browser_video_button") => "زر الفيديو",
            (_, "browser_video_button") => "Video button",
            (Locale::Fr, "browser_ask") => "Demander avant de télécharger",
            (Locale::Darija, "browser_ask") => "Sowwel qbel ma tnzzel",
            (Locale::Ar, "browser_ask") => "السؤال قبل التنزيل",
            (_, "browser_ask") => "Ask before downloading",
            (Locale::Fr, "browser_alt_click") => "Prise en main par Alt+clic",
            (Locale::Darija, "browser_alt_click") => "Khoud bi Alt+click",
            (Locale::Ar, "browser_alt_click") => "الالتقاط بـ Alt+نقر",
            (_, "browser_alt_click") => "Alt+click takeover",
            (Locale::Fr, "browser_page_panel") => "Panneau de la page",
            (Locale::Darija, "browser_page_panel") => "Panel dial s-sfha",
            (Locale::Ar, "browser_page_panel") => "لوحة الصفحة",
            (_, "browser_page_panel") => "Page panel",
            (Locale::Fr, "browser_notify_complete") => "Notifier à la fin",
            (Locale::Darija, "browser_notify_complete") => "3lemni melli ykml",
            (Locale::Ar, "browser_notify_complete") => "الإشعار عند الإكمال",
            (_, "browser_notify_complete") => "Notify on completion",
            (Locale::Fr, "browser_panel_links") => "Liens du panneau",
            (Locale::Darija, "browser_panel_links") => "Liens dial l-panel",
            (Locale::Ar, "browser_panel_links") => "روابط اللوحة",
            (_, "browser_panel_links") => "Panel links",
            (Locale::Fr, "browser_socket_wait") => "Attente socket",
            (Locale::Darija, "browser_socket_wait") => "Tsenna dial socket",
            (Locale::Ar, "browser_socket_wait") => "انتظار المقبس",
            (_, "browser_socket_wait") => "Socket wait",
            (Locale::Fr, "browser_send_referrer") => "Envoyer le référent",
            (Locale::Darija, "browser_send_referrer") => "Sift l-referrer",
            (Locale::Ar, "browser_send_referrer") => "إرسال المُحيل",
            (_, "browser_send_referrer") => "Send referrer",
            (Locale::Fr, "browser_capture_local") => "Capturer les liens locaux",
            (Locale::Darija, "browser_capture_local") => "Khoud liens locaux",
            (Locale::Ar, "browser_capture_local") => "التقاط الروابط المحلية",
            (_, "browser_capture_local") => "Capture local links",
            (Locale::Fr, "browser_prefer_ws") => "Préférer WebSocket",
            (Locale::Darija, "browser_prefer_ws") => "Fddel WebSocket",
            (Locale::Ar, "browser_prefer_ws") => "تفضيل WebSocket",
            (_, "browser_prefer_ws") => "Prefer WebSocket",
            (Locale::Fr, "browser_min_image") => "Plus petite image (Ko)",
            (Locale::Darija, "browser_min_image") => "Sghira image (KB)",
            (Locale::Ar, "browser_min_image") => "أصغر صورة (ك.ب)",
            (_, "browser_min_image") => "Smallest image (KB)",
            (Locale::Fr, "browser_host_name") => "Nom de l'hôte natif",
            (Locale::Darija, "browser_host_name") => "Smiya dial native host",
            (Locale::Ar, "browser_host_name") => "اسم المضيف الأصلي",
            (_, "browser_host_name") => "Native host name",
            (Locale::Fr, "browser_extension_id") => "ID de l'extension",
            (Locale::Darija, "browser_extension_id") => "ID dial l-extension",
            (Locale::Ar, "browser_extension_id") => "معرف الإضافة",
            (_, "browser_extension_id") => "Extension id",
            (Locale::Fr, "browser_intercept") => "Intercepter les téléchargements du navigateur",
            (Locale::Darija, "browser_intercept") => "Khoud t-tnzil dial l-navigateur",
            (Locale::Ar, "browser_intercept") => "اعتراض تنزيلات المتصفح",
            (_, "browser_intercept") => "Intercept the downloads of the browser",
            (Locale::Fr, "browser_tell_notify") => {
                "Demander au navigateur d'afficher une notification"
            }
            (Locale::Darija, "browser_tell_notify") => "Goul l-navigateur ywrik notification",
            (Locale::Ar, "browser_tell_notify") => "اطلب من المتصفح إظهار إشعار",
            (_, "browser_tell_notify") => "Tell the browser to show a notification",
            (Locale::Fr, "browser_take_streams") => "Prendre aussi les flux m3u8, mpd et autres",
            (Locale::Darija, "browser_take_streams") => "Khoud hta m3u8, mpd w streams khrin",
            (Locale::Ar, "browser_take_streams") => "التقاط m3u8 وmpd وغيرها",
            (_, "browser_take_streams") => "Also take m3u8, mpd and other streams",
            (Locale::Fr, "browser_download_link") => "Télécharger le lien",
            (Locale::Darija, "browser_download_link") => "Nzzel r-rabet",
            (Locale::Ar, "browser_download_link") => "تنزيل الرابط",
            (_, "browser_download_link") => "Download link",
            (Locale::Fr, "browser_sniff") => "Détecter les médias de la page",
            (Locale::Darija, "browser_sniff") => "Qelleb 3la l-media f s-sfha",
            (Locale::Ar, "browser_sniff") => "اكتشاف الوسائط في الصفحة",
            (_, "browser_sniff") => "Sniff media on page",
            (Locale::Fr, "browser_menu_open") => "Ouvrir le gestionnaire FlowGet",
            (Locale::Darija, "browser_menu_open") => "Hell FlowGet",
            (Locale::Ar, "browser_menu_open") => "فتح مدير FlowGet",
            (_, "browser_menu_open") => "Open FlowGet manager",
            (Locale::Fr, "browser_take_alt") => "Prendre un lien avec Alt+clic quand l'app tourne",
            (Locale::Darija, "browser_take_alt") => "Khoud rabet b Alt+click melli l-app khdama",
            (Locale::Ar, "browser_take_alt") => "التقاط رابط بـ Alt+نقر عندما يعمل التطبيق",
            (_, "browser_take_alt") => "Take a link with Alt+click when the app is running",
            (Locale::Fr, "browser_show_panel") => "Afficher le panneau des liens de la page",
            (Locale::Darija, "browser_show_panel") => "Wri panel dial liens s-sfha",
            (Locale::Ar, "browser_show_panel") => "إظهار لوحة روابط الصفحة",
            (_, "browser_show_panel") => "Show the panel of page links",
            (Locale::Fr, "browser_notify_file") => {
                "Notification du navigateur à la fin d'un fichier"
            }
            (Locale::Darija, "browser_notify_file") => {
                "Notification f n-navigateur melli ykml l-fichier"
            }
            (Locale::Ar, "browser_notify_file") => "إشعار المتصفح عند انتهاء ملف",
            (_, "browser_notify_file") => "Browser notification when a file finishes",
            (Locale::Fr, "browser_send_page_referrer") => "Envoyer le référent de la page",
            (Locale::Darija, "browser_send_page_referrer") => "Sift l-referrer dial s-sfha",
            (Locale::Ar, "browser_send_page_referrer") => "إرسال مُحيل الصفحة",
            (_, "browser_send_page_referrer") => "Send the referrer of the page",
            (Locale::Fr, "browser_take_local") => "Prendre aussi localhost et les adresses privées",
            (Locale::Darija, "browser_take_local") => "Khoud hta localhost w les adresses privées",
            (Locale::Ar, "browser_take_local") => "التقاط localhost والعناوين الخاصة",
            (_, "browser_take_local") => "Also take localhost and private addresses",
            (Locale::Fr, "browser_try_ws") => "Essayer le WebSocket avant la messagerie native",
            (Locale::Darija, "browser_try_ws") => "Jerreb WebSocket qbel native messaging",
            (Locale::Ar, "browser_try_ws") => "تجربة WebSocket قبل المراسلة الأصلية",
            (_, "browser_try_ws") => "Try the WebSocket before native messaging",
            (Locale::Fr, "browser_intro") => {
                "L'extension envoie les liens cliqués à cette application."
            }
            (Locale::Darija, "browser_intro") => {
                "L-extension katsift lik les liens li kteklicki l had l-app."
            }
            (Locale::Ar, "browser_intro") => "تُرسل الإضافة الروابط التي تنقرها إلى هذا التطبيق.",
            (_, "browser_intro") => "The extension sends the links you click to this app.",
            (Locale::Fr, "browser_file_types") => "Types de fichiers à capturer automatiquement",
            (Locale::Darija, "browser_file_types") => {
                "Types dial les fichiers li ttkhod automatiquement"
            }
            (Locale::Ar, "browser_file_types") => "أنواع الملفات للالتقاط التلقائي",
            (_, "browser_file_types") => "File types to auto-capture",
            (Locale::Fr, "browser_file_types_hint") => {
                "Extensions séparées par des espaces. Correspond à la liste par défaut."
            }
            (Locale::Darija, "browser_file_types_hint") => {
                "Extensions mfsulin b l-faragh. Bhal la liste par défaut."
            }
            (Locale::Ar, "browser_file_types_hint") => {
                "امتدادات مفصولة بمسافات. تطابق القائمة الافتراضية."
            }
            (_, "browser_file_types_hint") => {
                "Extensions separated by spaces. Matches the default list."
            }
            (Locale::Fr, "browser_excluded") => "Sites exclus (pas de capture auto)",
            (Locale::Darija, "browser_excluded") => "Sites msthenya (bla capture auto)",
            (Locale::Ar, "browser_excluded") => "مواقع مستثناة (بدون التقاط تلقائي)",
            (_, "browser_excluded") => "Excluded sites (no auto-capture)",
            (Locale::Fr, "browser_excluded_hint") => "Un motif par ligne. Utilisez * comme joker.",
            (Locale::Darija, "browser_excluded_hint") => {
                "Motif f koull ster. Khdem b * bhal wildcard."
            }
            (Locale::Ar, "browser_excluded_hint") => "نمط لكل سطر. استخدم * كبديل.",
            (_, "browser_excluded_hint") => "One pattern per line. Use * for wildcards.",
            (Locale::Fr, "browser_menu_options") => "Options du menu contextuel",
            (Locale::Darija, "browser_menu_options") => "Options dial menu contextuel",
            (Locale::Ar, "browser_menu_options") => "خيارات قائمة السياق",
            (_, "browser_menu_options") => "Context menu options",
            (Locale::Fr, "browser_capture_panel") => "Capture et panneau",
            (Locale::Darija, "browser_capture_panel") => "Capture w panel",
            (Locale::Ar, "browser_capture_panel") => "الالتقاط واللوحة",
            (_, "browser_capture_panel") => "Capture and panel",
            (Locale::Fr, "browser_all_images") => "Télécharger toutes les images",
            (Locale::Darija, "browser_all_images") => "Nzzel ga3 t-swar",
            (Locale::Ar, "browser_all_images") => "تنزيل كل الصور",
            (_, "browser_all_images") => "Download all images",
            (Locale::Fr, "browser_advanced") => "Avancé",
            (Locale::Darija, "browser_advanced") => "Motqaddem",
            (Locale::Ar, "browser_advanced") => "متقدم",
            (_, "browser_advanced") => "Advanced",
            (Locale::Fr, "pending_approval") => "En attente d'approbation",
            (Locale::Darija, "pending_approval") => "Tsenna l-muwafaqa",
            (Locale::Ar, "pending_approval") => "في انتظار الموافقة",
            (_, "pending_approval") => "Waiting for approval",
            (Locale::Fr, "approve") => "Télécharger",
            (Locale::Darija, "approve") => "Nzzel",
            (Locale::Ar, "approve") => "تنزيل",
            (_, "approve") => "Download",
            (Locale::Fr, "reject") => "Rejeter",
            (Locale::Darija, "reject") => "Rfed",
            (Locale::Ar, "reject") => "رفض",
            (_, "reject") => "Reject",
            (Locale::Fr, "pending_help") => "Ces téléchargements viennent du navigateur et attendent votre accord. Rien n'est téléchargé avant.",
            (Locale::Darija, "pending_help") => "Had t-tnzil ja mn n-navigateur w kitsenna. Walu ma kiyttnzel qbel ma twafeq.",
            (Locale::Ar, "pending_help") => "هذه التنزيلات جاءت من المتصفح وتنتظر موافقتك. لا يُنزَّل شيء قبل الموافقة.",
            (_, "pending_help") => "These downloads came from the browser and wait for you. Nothing is fetched until you approve one.",
            (Locale::Fr, "approve_all") => "Tout télécharger",
            (Locale::Darija, "approve_all") => "Nzzel ga3",
            (Locale::Ar, "approve_all") => "تنزيل الكل",
            (_, "approve_all") => "Download all",
            (Locale::Fr, "reject_all") => "Tout rejeter",
            (Locale::Darija, "reject_all") => "Rfed ga3",
            (Locale::Ar, "reject_all") => "رفض الكل",
            (_, "reject_all") => "Reject all",
            (Locale::Fr, "auto_start_captures") => "Démarrer les captures sans demander",
            (Locale::Darija, "auto_start_captures") => "Bda t-tnzil l-mutqatad bla ma tsewwel",
            (Locale::Ar, "auto_start_captures") => "بدء التنزيلات الملتقطة دون سؤال",
            (_, "auto_start_captures") => "Start captured downloads without asking",
            (Locale::Fr, "capture_log") => "Ce que le navigateur a demandé",
            (Locale::Darija, "capture_log") => "Chno talb n-navigateur",
            (Locale::Ar, "capture_log") => "ما طلبه المتصفح",
            (_, "capture_log") => "What the browser asked for",
            (Locale::Fr, "capture_log_empty") => "Rien pour l'instant : le pont n'a reçu aucune demande.",
            (Locale::Darija, "capture_log_empty") => "Walu daba: l-jisr ma wselou hta talab.",
            (Locale::Ar, "capture_log_empty") => "لا شيء بعد: لم يصل الجسر أي طلب.",
            (_, "capture_log_empty") => "Nothing yet: the bridge has not been asked for anything.",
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

    /// Every language answers every key it was given: a key translated in
    /// French and forgotten in Darija is worse than no key at all, because it
    /// shows a French word to a Darija reader (or the raw key to everybody).
    #[test]
    fn every_added_key_is_translated_in_every_language() {
        let source = include_str!("i18n.rs");
        let mut keys: Vec<&str> = Vec::new();
        for line in source.lines() {
            let Some(rest) = line.trim().strip_prefix("(Locale::Fr, \"") else {
                continue;
            };
            let Some(key) = rest.split('"').next() else {
                continue;
            };
            if keys.contains(&key) {
                continue;
            }
            keys.push(key);
        }
        assert!(keys.len() > 100, "the table is read: {} keys", keys.len());
        for key in keys {
            for locale in Locale::ALL {
                let text = locale.tr(key);
                assert!(!text.is_empty(), "{locale:?} has no text for {key}");
                assert_ne!(text, key, "{locale:?} answers {key} with the key itself");
            }
        }
    }

    #[test]
    fn languages_have_codes_and_names() {
        assert_eq!(Locale::Fr.code(), "fr");
        assert_eq!(Locale::Ar.code(), "ar");
        assert_eq!(Locale::Darija.name(), "Darija");
    }
}
