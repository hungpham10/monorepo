interface StoreTheme {
  gradient: string;
  bgLight: string;
  border: string;
  text: string;
  accent: string;
}

interface StoreMeta {
  shortName: string;
  website: string | null;
  phone: string | null;
  description: string;
  badge: string;
  theme: StoreTheme;
}

export const storeMetadata: Record<string, StoreMeta> = {
  "CÔNG TY VÀNG BẠC ĐÁ QUÝ SÀI GÒN - SJC": {
    shortName: "SJC",
    website: "https://sjc.com.vn",
    phone: "028 3929 6016",
    description:
      "SJC (Saigon Jewelry Company) là thương hiệu vàng quốc gia của Việt Nam. Được thành lập từ năm 1988, SJC đã trở thành biểu tượng của niềm tin, uy tín và chất lượng. Sản phẩm vàng miếng SJC luôn là lựa chọn lưu trữ và đầu tư hàng đầu tại thị trường Việt Nam.",
    badge: "Thương hiệu quốc gia",
    theme: {
      gradient: "from-amber-600 to-yellow-500",
      bgLight: "bg-amber-50",
      border: "border-amber-200",
      text: "text-amber-700",
      accent: "bg-amber-600",
    },
  },
  "TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ DOJI": {
    shortName: "DOJI",
    website: "https://doji.vn",
    phone: "1800 1168",
    description:
      "Tập đoàn Vàng bạc Đá quý DOJI là một trong những doanh nghiệp tư nhân lớn nhất Việt Nam. DOJI nổi tiếng với các dòng sản phẩm vàng ép vỉ thương hiệu độc quyền, trang sức cao cấp, kim cương và đá quý thiên nhiên tinh xảo vượt trội.",
    badge: "Tập đoàn lớn nhất",
    theme: {
      gradient: "from-red-600 to-amber-500",
      bgLight: "bg-red-50",
      border: "border-red-200",
      text: "text-red-700",
      accent: "bg-red-600",
    },
  },
  "CÔNG TY TNHH BẢO TÍN MINH CHÂU": {
    shortName: "Bảo Tín Minh Châu",
    website: "https://btmc.vn",
    phone: "1800 5858 99",
    description:
      "Bảo Tín Minh Châu là thương hiệu chế tác vàng bạc đá quý lâu đời bậc nhất miền Bắc. Nổi bật với sản phẩm Vàng rồng Thăng Long 999.9 cùng các công nghệ chế tác tiên tiến từ Đức, Ý, Nhật Bản đảm bảo tính chính xác về hàm lượng vàng.",
    badge: "Lâu đời & Uy tín",
    theme: {
      gradient: "from-emerald-800 to-amber-600",
      bgLight: "bg-emerald-50",
      border: "border-emerald-200",
      text: "text-emerald-700",
      accent: "bg-emerald-800",
    },
  },
  "TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ PHÚ QUÝ": {
    shortName: "Phú Quý",
    website: "https://phuquy.com.vn",
    phone: "1800 599 995",
    description:
      "Phú Quý được thành lập từ năm 2003, là trung tâm phân phối các dòng sản phẩm vàng miếng SJC, nhẫn tròn trơn Phú Quý 999.9 và các dòng trang sức cưới cao cấp độc bản được người tiêu dùng đánh giá cao.",
    badge: "Mỹ nghệ tinh xảo",
    theme: {
      gradient: "from-slate-900 to-amber-600",
      bgLight: "bg-slate-50",
      border: "border-slate-200",
      text: "text-slate-800",
      accent: "bg-slate-900",
    },
  },
  ANCARAT: {
    shortName: "Ancarat",
    website: "https://ancarat.com",
    phone: "1900 6889",
    description:
      "Ancarat là thương hiệu vàng phong thủy số 1 tại Việt Nam. Tiên phong thiết kế trang sức vàng 24K 9999 kết hợp cùng dây tết thủ công, đá quý phong thủy hộ mệnh, tỳ hưu chiêu tài lộc và bộ sưu tập 12 con giáp độc đáo.",
    badge: "Vàng Phong Thủy #1",
    theme: {
      gradient: "from-red-700 to-orange-500",
      bgLight: "bg-orange-50",
      border: "border-orange-200",
      text: "text-orange-700",
      accent: "bg-orange-600",
    },
  },
  "VÀNG MI HỒNG": {
    shortName: "Mi Hồng",
    website: "https://mihong.vn",
    phone: "028 3841 0068",
    description:
      "Vàng Mi Hồng là cái tên quen thuộc và cực kỳ uy tín tại khu vực TP. Hồ Chí Minh và Nam Bộ. Với mạng lưới cửa hàng rộng khắp, Mi Hồng cung cấp dịch vụ giao dịch nhanh chóng, đáng tin cậy cùng chính sách giá minh bạch tốt bậc nhất thị trường.",
    badge: "Phổ biến miền Nam",
    theme: {
      gradient: "from-red-600 to-yellow-500",
      bgLight: "bg-yellow-50",
      border: "border-yellow-200",
      text: "text-red-700",
      accent: "bg-red-600",
    },
  },
  "CÔNG TY TNHH VÀNG BẠC ĐÁ QUÝ HUY THANH": {
    shortName: "Huy Thanh Jewelry",
    website: "https://huythanhjewelry.vn",
    phone: "1900 633 428",
    description:
      "Huy Thanh Jewelry mang phong cách thiết kế trẻ trung, hiện đại và lãng mạn của Hàn Quốc. Nổi tiếng với các dòng nhẫn cưới đa dạng kiểu dáng chất lượng vàng đúng chuẩn quốc tế và giá cả cực kỳ phù hợp cho các cặp đôi trẻ.",
    badge: "Nhẫn cưới trẻ trung",
    theme: {
      gradient: "from-rose-500 to-orange-400",
      bgLight: "bg-rose-50",
      border: "border-rose-200",
      text: "text-rose-700",
      accent: "bg-rose-500",
    },
  },
  "AJC - CÔNG TY CỔ PHẦN VÀNG BẠC ĐÁ QUÝ ASEAN": {
    shortName: "AJC",
    website: "http://ajc.com.vn",
    phone: "024 3766 8668",
    description:
      "AJC trực thuộc Ngân hàng SEABank, là đơn vị kinh doanh vàng bạc đá quý uy tín bậc nhất, sở hữu quy trình kiểm định chất lượng chặt chẽ cùng các nghệ nhân kim hoàn tay nghề cao, chuyên chế tác các sản phẩm quà tặng vàng doanh nghiệp.",
    badge: "Liên kết SeABank",
    theme: {
      gradient: "from-blue-800 to-amber-500",
      bgLight: "bg-blue-50",
      border: "border-blue-200",
      text: "text-blue-700",
      accent: "bg-blue-800",
    },
  },
  "TẬP ĐOÀN VÀNG BẠC ĐÁ QUÝ KIM TÍN": {
    shortName: "Kim Tín",
    website: "https://kimtin.com.vn",
    phone: "024 3942 6666",
    description:
      "Tập đoàn Vàng bạc Đá quý Kim Tín là doanh nghiệp uy tín lâu đời với triết lý kinh doanh 'Giữ uy tín như giữ vàng'. Kim Tín chuyên cung cấp các dòng sản phẩm vàng mỹ nghệ 999.9 chất lượng cao và dịch vụ kim hoàn chuyên nghiệp.",
    badge: "Uy tín như giữ vàng",
    theme: {
      gradient: "from-amber-700 to-yellow-600",
      bgLight: "bg-amber-50/50",
      border: "border-amber-200",
      text: "text-amber-800",
      accent: "bg-amber-700",
    },
  },
};

export const defaultTheme: StoreTheme = {
  gradient: "from-slate-700 to-slate-500",
  bgLight: "bg-slate-50",
  border: "border-slate-200",
  text: "text-slate-700",
  accent: "bg-slate-700",
};

export function getStoreMeta(name: string): StoreMeta {
  const cleanName = String(name || "").trim();

  if (storeMetadata[cleanName]) {
    return storeMetadata[cleanName];
  }

  for (const key of Object.keys(storeMetadata)) {
    if (
      cleanName
        .toLowerCase()
        .includes(storeMetadata[key].shortName.toLowerCase()) ||
      key.toLowerCase().includes(cleanName.toLowerCase())
    ) {
      return storeMetadata[key];
    }
  }

  return {
    shortName: cleanName.split("-")[0].trim().slice(0, 25),
    website: null,
    phone: null,
    description: `Tiệm vàng ${cleanName} chuyên cung cấp các loại sản phẩm vàng bạc trang sức, vàng miếng giao dịch uy tín tại thị trường Việt Nam.`,
    badge: "Tiệm vàng uy tín",
    theme: defaultTheme,
  };
}
