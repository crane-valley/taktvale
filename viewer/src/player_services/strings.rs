//! Player interface strings in Language::ALL order. Keep the action
//! identifier stable when editing the text, including its English column.
use taktvale_windows::player::{Language, Localized};

macro_rules! messages {
    ($($name:ident => $words:expr,)+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(crate) enum Text { $($name,)+ }
        const MESSAGES:&[(Text,Localized<&str>)]=&[$((Text::$name,Localized($words)),)+];
    }
}

messages! {
    Controls => ["Controls", "操作設定", "操作设置", "操作設定", "조작 설정",
        "Steuerung", "Commandes", "Controles", "Controles", "Управление"],
    Options => ["Preferences", "環境設定", "偏好设置", "偏好設定", "환경 설정",
        "Einstellungen", "Préférences", "Preferencias", "Preferências", "Параметры"],
    Volume => ["Effects volume", "効果音の音量", "音效音量", "音效音量", "효과음 볼륨",
        "Effektlautstärke", "Volume des effets", "Volumen de efectos", "Volume dos efeitos", "Громкость эффектов"],
    Muted => ["Muted", "消音", "静音", "靜音", "음소거",
        "Stumm", "Muet", "Silencio", "Sem som", "Без звука"],
    Offline => ["Audio unavailable", "音声を利用できません", "音频不可用", "無法使用音訊", "오디오 사용 불가",
        "Kein Ton verfügbar", "Audio indisponible", "Audio no disponible", "Áudio indisponível", "Звук недоступен"],
    Keyboard => ["Keyboard", "キーボード", "键盘", "鍵盤", "키보드",
        "Tastatur", "Clavier", "Teclado", "Teclado", "Клавиатура"],
    Language => ["Language", "言語", "语言", "語言", "언어",
        "Sprache", "Langue", "Idioma", "Idioma", "Язык"],
    System => ["System", "システム", "跟随系统", "跟隨系統", "시스템",
        "System", "Système", "Sistema", "Sistema", "Системный"],
    Display => ["Display mode", "表示モード", "显示模式", "顯示模式", "화면 모드",
        "Anzeigemodus", "Mode d’affichage", "Modo de pantalla", "Modo de tela", "Режим экрана"],
    Window => ["Windowed", "ウィンドウ", "窗口", "視窗", "창 모드",
        "Fenster", "Fenêtré", "Ventana", "Janela", "В окне"],
    Borderless => ["Borderless fullscreen", "仮想フルスクリーン", "无边框全屏", "無邊框全螢幕", "테두리 없는 전체 화면",
        "Randloses Vollbild", "Plein écran sans bordure", "Pantalla completa sin bordes", "Tela cheia sem bordas", "Весь экран без рамки"],
    Inactive => ["When out of focus", "非アクティブ時", "窗口失去焦点时", "視窗失去焦點時", "비활성 상태",
        "Im Hintergrund", "En arrière-plan", "En segundo plano", "Em segundo plano", "В фоновом режиме"],
    Stop => ["Pause", "一時停止", "暂停", "暫停", "일시 정지",
        "Pause", "Pause", "Pausar", "Pausar", "Пауза"],
    Continue => ["Keep running", "そのまま継続", "继续运行", "繼續執行", "계속 실행",
        "Weiterlaufen", "Continuer", "Seguir jugando", "Continuar", "Продолжить"],
    Reduce => ["Limit to 15 FPS", "上限 15 FPS で継続", "限制为 15 FPS", "限制為 15 FPS", "최대 15 FPS",
        "Maximal 15 FPS", "Limiter à 15 FPS", "Limitar a 15 FPS", "Limitar a 15 FPS", "Не более 15 FPS"],
    Controller => ["Controller", "コントローラー", "控制器", "控制器", "컨트롤러",
        "Controller", "Manette", "Mando", "Controle", "Геймпад"],
    Auto => ["Automatic", "自動", "自动", "自動", "자동",
        "Automatisch", "Automatique", "Automático", "Automático", "Автоматически"],
    Size => ["Menu text size", "メニュー文字サイズ", "菜单文字大小", "選單文字大小", "메뉴 글자 크기",
        "Menüschriftgröße", "Taille du texte du menu", "Texto del menú", "Texto do menu", "Размер текста меню"],
    Sensitivity => ["Camera sensitivity", "カメラ感度", "镜头灵敏度", "鏡頭靈敏度", "카메라 감도",
        "Kameraempfindlichkeit", "Sensibilité de la caméra", "Sensibilidad de la cámara", "Sensibilidade da câmera", "Чувствительность камеры"],
    Mode => ["Camera drag and LT / L2", "ドラッグと LT / L2", "拖动和 LT / L2", "拖曳與 LT / L2", "드래그 및 LT / L2",
        "Kamerazug und LT / L2", "Glisser et LT / L2", "Arrastre y LT / L2", "Arraste e LT / L2", "Перетаскивание и LT / L2"],
    Hold => ["Hold", "長押し", "按住", "按住", "누르고 있기",
        "Gedrückt halten", "Maintenir", "Mantener pulsado", "Segurar", "Удерживать"],
    Toggle => ["Toggle", "押すたび切り替え", "切换", "切換", "누를 때마다 전환",
        "Umschalten", "Basculer", "Alternar", "Alternar", "Переключать"],
    FrameCap => ["FPS limit", "FPS 上限", "帧率上限", "幀率上限", "최대 FPS",
        "FPS-Limit", "Limite de FPS", "Límite de FPS", "Limite de FPS", "Лимит FPS"],
    ByGame => ["Game default", "ゲームに従う", "游戏默认", "遊戲預設", "게임 기본값",
        "Spielvorgabe", "Valeur du jeu", "Según el juego", "Padrão do jogo", "Как в игре"],
    Exit => ["Exit game", "ゲームを終了", "退出游戏", "結束遊戲", "게임 종료",
        "Spiel beenden", "Quitter le jeu", "Salir del juego", "Sair do jogo", "Выйти из игры"],
    Confirm => ["Press again to exit", "もう一度押して終了", "再次按下以退出", "再按一次以結束", "한 번 더 눌러 종료",
        "Zum Beenden erneut drücken", "Confirmer pour quitter", "Pulsa otra vez para salir", "Pressione de novo para sair", "Нажмите ещё раз для выхода"],
    Change => ["Change", "変更", "更改", "變更", "변경",
        "Ändern", "Modifier", "Cambiar", "Alterar", "Изменить"],
    Save => ["Save", "保存", "保存", "儲存", "저장",
        "Speichern", "Enregistrer", "Guardar", "Salvar", "Сохранить"],
    Reset => ["Reset", "初期化", "重置", "重設", "초기화",
        "Zurücksetzen", "Rétablir", "Restablecer", "Restaurar", "Сброс"],
    Close => ["Close", "閉じる", "关闭", "關閉", "닫기",
        "Schließen", "Fermer", "Cerrar", "Fechar", "Закрыть"],
    Tab => ["Switch tab", "タブ切替", "切换标签", "切換頁籤", "탭 전환",
        "Tab wechseln", "Changer d’onglet", "Cambiar pestaña", "Alternar aba", "Сменить вкладку"],
    Live => ["The session continues while settings are open.", "設定中もゲームは進みます。", "设置时游戏仍在继续。", "設定時遊戲仍會繼續。", "설정 중에도 게임은 진행됩니다.",
        "Das Spiel läuft im Menü weiter.", "Le jeu continue pendant les réglages.", "La partida continúa durante los ajustes.", "O jogo continua durante os ajustes.", "Во время настройки игра продолжается."],
    Edited => ["Unsaved changes", "未保存の変更があります", "更改未保存", "尚未儲存變更", "저장하지 않은 변경 사항",
        "Ungespeicherte Änderungen", "Modifications non enregistrées", "Cambios sin guardar", "Alterações não salvas", "Изменения не сохранены"],
    Saved => ["Saved on this PC", "このPCに保存しました", "已保存到此电脑", "已儲存到這台電腦", "이 PC에 저장됨",
        "Auf diesem PC gespeichert", "Enregistré sur ce PC", "Guardado en este PC", "Salvo neste PC", "Сохранено на этом ПК"],
    Failed => ["Could not save. Check local settings.", "保存できません。設定ファイルを確認してください。", "保存失败。请检查本地设置。", "儲存失敗。請檢查本機設定。", "저장 실패. 로컬 설정을 확인하세요.",
        "Speichern fehlgeschlagen. Lokale Einstellungen prüfen.", "Échec de l’enregistrement. Vérifiez les paramètres locaux.", "No se pudo guardar. Revisa los ajustes locales.", "Falha ao salvar. Verifique as configurações locais.", "Не удалось сохранить. Проверьте локальные параметры."],
    BadFile => ["Could not load settings. Using defaults.", "読み込みに失敗したため初期設定を使用します。", "无法加载设置。使用默认值。", "無法載入設定。使用預設值。", "설정 로드 실패. 기본값을 사용합니다.",
        "Laden fehlgeschlagen. Standardwerte werden verwendet.", "Chargement impossible. Paramètres par défaut utilisés.", "Error de lectura. Se usarán los valores predeterminados.", "Falha ao carregar. Usando valores padrão.", "Ошибка загрузки. Используются исходные параметры."],
    Rebind => ["Press a letter, Space, Tab or Shift.", "英字、Space、Tab、Shiftのいずれかを押してください。", "请按字母键、空格键、Tab 或 Shift。", "請按字母鍵、空白鍵、Tab 或 Shift。", "문자 키, Space, Tab 또는 Shift를 누르세요.",
        "Buchstabe, Leertaste, Tab oder Shift drücken.", "Appuyez sur une lettre, Espace, Tab ou Maj.", "Pulsa una letra, Espacio, Tab o Mayús.", "Pressione uma letra, Espaço, Tab ou Shift.", "Нажмите букву, пробел, Tab или Shift."],
    PadBind => ["Press a button. Menu cancels.", "ボタンを押してください。メニューで取消。", "请按按钮。按菜单键取消。", "請按按鈕。按選單鍵取消。", "버튼을 누르세요. 메뉴로 취소합니다.",
        "Taste drücken. Menü bricht ab.", "Appuyez sur une touche. Menu pour annuler.", "Pulsa un botón. Menú para cancelar.", "Pressione um botão. Menu para cancelar.", "Нажмите кнопку. Меню для отмены."],
    Stick => ["Left stick", "左スティック", "左摇杆", "左類比搖桿", "왼쪽 스틱",
        "Linker Stick", "Stick gauche", "Stick izquierdo", "Analógico esquerdo", "Левый стик"],
    Missing => ["Direct controller input unavailable. Try XInput.", "直接入力を利用できません。XInputをお試しください。", "直接输入不可用。请尝试 XInput。", "無法直接輸入。請嘗試 XInput。", "직접 입력 불가. XInput을 사용하세요.",
        "Direkte Eingabe fehlt. XInput versuchen.", "Entrée directe indisponible. Essayez XInput.", "Entrada directa no disponible. Prueba XInput.", "Entrada direta indisponível. Tente XInput.", "Нет прямого ввода. Попробуйте XInput."],
    Online => ["Online play continues in the background.", "オンラインではバックグラウンドでも進行します。", "联机游戏将在后台继续。", "線上遊戲會在背景繼續。", "온라인 게임은 백그라운드에서 계속됩니다.",
        "Onlinepartien laufen im Hintergrund weiter.", "Les parties en ligne continuent en arrière-plan.", "Las partidas en línea siguen en segundo plano.", "Partidas online continuam em segundo plano.", "Сетевая игра продолжается в фоновом режиме."],
    Forward => ["Move forward", "前進", "前进", "前進", "앞으로",
        "Vorwärts", "Avancer", "Avanzar", "Avançar", "Вперёд"],
    Back => ["Move back", "後退", "后退", "後退", "뒤로",
        "Rückwärts", "Reculer", "Retroceder", "Recuar", "Назад"],
    Left => ["Move left", "左に移動", "向左移动", "向左移動", "왼쪽 이동",
        "Nach links", "Aller à gauche", "Mover a la izquierda", "Mover à esquerda", "Влево"],
    Right => ["Move right", "右に移動", "向右移动", "向右移動", "오른쪽 이동",
        "Nach rechts", "Aller à droite", "Mover a la derecha", "Mover à direita", "Вправо"],
    Use => ["Use", "使う", "使用", "使用", "사용",
        "Benutzen", "Utiliser", "Usar", "Usar", "Использовать"],
    Eat => ["Eat", "食べる", "进食", "進食", "먹기",
        "Essen", "Manger", "Comer", "Comer", "Есть"],
    Light => ["Light attack", "弱攻撃", "轻攻击", "輕攻擊", "약한 공격",
        "Leichter Angriff", "Attaque légère", "Ataque ligero", "Ataque leve", "Лёгкая атака"],
    Heavy => ["Heavy attack", "強攻撃", "重攻击", "重攻擊", "강한 공격",
        "Schwerer Angriff", "Attaque lourde", "Ataque fuerte", "Ataque pesado", "Тяжёлая атака"],
    Jump => ["Jump / playback", "ジャンプ／再生", "跳跃或播放", "跳躍或播放", "점프 / 재생",
        "Springen / Wiedergabe", "Saut / Lecture", "Saltar / Reproducir", "Pular / Reproduzir", "Прыжок / Повтор"],
    Dodge => ["Dodge", "回避", "闪避", "閃避", "회피",
        "Ausweichen", "Esquive", "Esquivar", "Esquivar", "Уклонение"],
    AltDodge => ["Alternate dodge", "回避（予備）", "备用闪避", "備用閃避", "보조 회피",
        "Ausweichen (alternativ)", "Esquive secondaire", "Esquiva alternativa", "Esquiva alternativa", "Уклонение (доп.)"],
    Guide => ["Toggle guide", "ガイド切替", "切换引导", "切換導引", "가이드 전환",
        "Führung umschalten", "Activer le guide", "Alternar guía", "Alternar guia", "Переключить гид"],
    Pause => ["Local pause", "ローカル一時停止", "本地暂停", "本機暫停", "로컬 일시 정지",
        "Lokale Pause", "Pause locale", "Pausa local", "Pausa local", "Локальная пауза"],
    Markers => ["Markers", "マーカー", "标记", "標記", "표식",
        "Markierungen", "Repères", "Marcadores", "Marcadores", "Метки"],
    Hints => ["Hints", "ヒント", "提示", "提示", "힌트",
        "Hinweise", "Indices", "Pistas", "Dicas", "Подсказки"],
    Replay => ["Replay", "リプレイ", "重播", "重播", "다시 보기",
        "Wiederholen", "Rejouer", "Repetir", "Repetir", "Повтор"],
    NextTarget => ["Next target", "次の対象", "下一个目标", "下一個目標", "다음 대상",
        "Nächstes Ziel", "Cible suivante", "Objetivo siguiente", "Próximo alvo", "Следующая цель"],
    Gather => ["Gather", "採集", "采集", "採集", "채집",
        "Sammeln", "Récolter", "Recolectar", "Coletar", "Собрать"],
    NextItem => ["Next item", "次のアイテム", "下一个物品", "下一個物品", "다음 아이템",
        "Nächster Gegenstand", "Objet suivant", "Objeto siguiente", "Próximo item", "Следующий предмет"],
    Give => ["Give", "渡す", "给予", "給予", "주기",
        "Geben", "Donner", "Dar", "Dar", "Отдать"],
    Take => ["Take", "受け取る", "拿取", "拿取", "받기",
        "Nehmen", "Prendre", "Recoger", "Pegar", "Взять"],
    Board => ["Make board", "板を作る", "制作木板", "製作木板", "판자 만들기",
        "Brett herstellen", "Fabriquer une planche", "Fabricar tablón", "Fazer tábua", "Изготовить доску"],
    Axe => ["Make axe", "斧を作る", "制作斧头", "製作斧頭", "도끼 만들기",
        "Axt herstellen", "Fabriquer une hache", "Fabricar hacha", "Fazer machado", "Изготовить топор"],
    Storehouse => ["Storehouse", "倉庫", "仓库", "倉庫", "창고",
        "Lagerhaus", "Entrepôt", "Almacén", "Armazém", "Склад"],
    Hearth => ["Hearth", "かまど", "炉灶", "爐灶", "화덕",
        "Feuerstelle", "Foyer", "Fogón", "Lareira", "Очаг"],
    Cabin => ["Cabin", "小屋", "小屋", "小屋", "오두막",
        "Hütte", "Cabane", "Cabaña", "Cabana", "Хижина"],
    Wake => ["Wake region", "地域を有効化", "激活区域", "啟用區域", "지역 활성화",
        "Region aktivieren", "Activer la région", "Activar región", "Ativar região", "Активировать регион"],
    Wait => ["Wait", "待機", "等待", "等待", "대기",
        "Warten", "Attendre", "Esperar", "Esperar", "Ждать"],
    View => ["View", "視点", "视角", "視角", "시점",
        "Ansicht", "Vue", "Vista", "Câmera", "Обзор"],
    Help => ["Help", "ヘルプ", "帮助", "說明", "도움말",
        "Hilfe", "Aide", "Ayuda", "Ajuda", "Справка"],
}

/// The compiler checks the count argument in each localized string.
pub(super) fn action_count(language: Language, n: usize) -> String {
    use Language::*;
    use taktvale_windows::player::Cardinal::*;
    match (language, language.cardinal(n)) {
        (English, One) => format!("{n} action"),
        (English, _) => format!("{n} actions"),
        (Japanese, _) => format!("操作 {n} 件"),
        (Simplified, _) => format!("{n} 项操作"),
        (Traditional, _) => format!("{n} 個動作"),
        (Korean, _) => format!("동작 {n}개"),
        (German, One) => format!("{n} Aktion"),
        (German, _) => format!("{n} Aktionen"),
        (French, One) => format!("{n} commande"),
        (French, _) => format!("{n} commandes"),
        (Spanish, One) => format!("{n} acción"),
        (Spanish, _) => format!("{n} acciones"),
        (Brazilian, One) => format!("{n} ação"),
        (Brazilian, _) => format!("{n} ações"),
        (Russian, One) => format!("{n} действие"),
        (Russian, Few) => format!("{n} действия"),
        (Russian, _) => format!("{n} действий"),
    }
}

impl Text {
    pub fn get(self, language: Language) -> &'static str {
        MESSAGES[self as usize].1.get(language)
    }
}

pub(super) const NAMES: Localized<&str> = Localized([
    "English",
    "日本語",
    "简体中文",
    "繁體中文",
    "한국어",
    "Deutsch",
    "Français",
    "Español (España)",
    "Português (Brasil)",
    "Русский",
]);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_message_has_all_translations() {
        for (i, (key, _)) in MESSAGES.iter().enumerate() {
            assert_eq!(i, *key as usize);
            for language in Language::ALL {
                let label = key.get(language);
                assert!(
                    !label.trim().is_empty() && !label.contains(['\n', '\r', '\0', '\u{fffd}'])
                );
            }
        }
    }
    #[test]
    fn counts_keep_the_argument_in_each_language() {
        for language in Language::ALL {
            for n in [0, 1, 2, 11, 16, 20, 21, 102, 500] {
                assert_eq!(action_count(language, n).matches(&n.to_string()).count(), 1);
            }
        }
        assert_eq!(action_count(Language::Russian, 22), "22 действия");
    }
    #[test]
    #[ignore = "requires fonts for all ten languages"]
    fn installed_fonts_cover_the_entire_catalog() {
        for language in Language::ALL {
            let count = action_count(language, 22);
            for label in MESSAGES
                .iter()
                .map(|(key, _)| key.get(language))
                .chain([*NAMES.get(language), count.as_str()])
            {
                let mask = taktvale_windows::player::text::label(language, label, 24);
                assert!(
                    mask.is_some_and(|m| !m.runs.is_empty()),
                    "missing glyph in {language:?}: {label}"
                );
            }
        }
    }
}
