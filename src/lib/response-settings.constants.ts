interface ResponseLengthOption {
  id: "short" | "medium" | "auto";
  title: string;
  description: string;
}

interface LanguageOption {
  id: string;
  name: string;
  flag: string;
}

export const RESPONSE_LENGTHS: ResponseLengthOption[] = [
  {
    id: "short",
    title: "Short",
    description:
      "Best for quick answers, summaries, and when you need to save time",
  },
  {
    id: "medium",
    title: "Medium",
    description: "Balanced responses with adequate explanations for most tasks",
  },
  {
    id: "auto",
    title: "Auto",
    description:
      "AI determines the best length based on your question's complexity",
  },
];

export const LANGUAGES: LanguageOption[] = [
  {
    id: "english",
    name: "English",
    flag: "🇺🇸",
  },
  {
    id: "spanish",
    name: "Spanish",
    flag: "🇪🇸",
  },
  {
    id: "french",
    name: "French",
    flag: "🇫🇷",
  },
  {
    id: "german",
    name: "German",
    flag: "🇩🇪",
  },
  {
    id: "italian",
    name: "Italian",
    flag: "🇮🇹",
  },
  {
    id: "portuguese",
    name: "Portuguese",
    flag: "🇵🇹",
  },
  {
    id: "dutch",
    name: "Dutch",
    flag: "🇳🇱",
  },
  {
    id: "russian",
    name: "Russian",
    flag: "🇷🇺",
  },
  {
    id: "chinese",
    name: "Chinese",
    flag: "🇨🇳",
  },
  {
    id: "japanese",
    name: "Japanese",
    flag: "🇯🇵",
  },
  {
    id: "korean",
    name: "Korean",
    flag: "🇰🇷",
  },
  {
    id: "arabic",
    name: "Arabic",
    flag: "🇸🇦",
  },
  {
    id: "turkish",
    name: "Turkish",
    flag: "🇹🇷",
  },
  {
    id: "polish",
    name: "Polish",
    flag: "🇵🇱",
  },
  {
    id: "swedish",
    name: "Swedish",
    flag: "🇸🇪",
  },
  {
    id: "norwegian",
    name: "Norwegian",
    flag: "🇳🇴",
  },
  {
    id: "danish",
    name: "Danish",
    flag: "🇩🇰",
  },
  {
    id: "finnish",
    name: "Finnish",
    flag: "🇫🇮",
  },
  {
    id: "greek",
    name: "Greek",
    flag: "🇬🇷",
  },
  {
    id: "czech",
    name: "Czech",
    flag: "🇨🇿",
  },
  {
    id: "hungarian",
    name: "Hungarian",
    flag: "🇭🇺",
  },
  {
    id: "romanian",
    name: "Romanian",
    flag: "🇷🇴",
  },
  {
    id: "ukrainian",
    name: "Ukrainian",
    flag: "🇺🇦",
  },
  {
    id: "vietnamese",
    name: "Vietnamese",
    flag: "🇻🇳",
  },
  {
    id: "thai",
    name: "Thai",
    flag: "🇹🇭",
  },
  {
    id: "indonesian",
    name: "Indonesian",
    flag: "🇮🇩",
  },
  {
    id: "malay",
    name: "Malay",
    flag: "🇲🇾",
  },
  {
    id: "hebrew",
    name: "Hebrew",
    flag: "🇮🇱",
  },
  {
    id: "filipino",
    name: "Filipino",
    flag: "🇵🇭",
  },
];
