//! The standards' own names for EXIF/TIFF/DNG/GPS tags and their enumerations.

pub const TIFF: &[(u16, &str)] = &[
    (0xFE, "NewSubfileType"), (0xFF, "SubfileType"), (0x100, "ImageWidth"), (0x101, "ImageLength"),
    (0x102, "BitsPerSample"), (0x103, "Compression"), (0x106, "PhotometricInterpretation"), (0x107, "Thresholding"),
    (0x108, "CellWidth"), (0x109, "CellLength"), (0x10A, "FillOrder"), (0x10D, "DocumentName"),
    (0x10E, "ImageDescription"), (0x10F, "Make"), (0x110, "Model"), (0x111, "StripOffsets"), (0x112, "Orientation"),
    (0x115, "SamplesPerPixel"), (0x116, "RowsPerStrip"), (0x117, "StripByteCounts"), (0x118, "MinSampleValue"),
    (0x119, "MaxSampleValue"), (0x11A, "XResolution"), (0x11B, "YResolution"), (0x11C, "PlanarConfiguration"),
    (0x11D, "PageName"), (0x11E, "XPosition"), (0x11F, "YPosition"), (0x120, "FreeOffsets"), (0x121, "FreeByteCounts"),
    (0x122, "GrayResponseUnit"), (0x123, "GrayResponseCurve"), (0x124, "T4Options"), (0x125, "T6Options"),
    (0x128, "ResolutionUnit"), (0x129, "PageNumber"), (0x12D, "TransferFunction"), (0x131, "Software"),
    (0x132, "DateTime"), (0x13B, "Artist"), (0x13C, "HostComputer"), (0x13D, "Predictor"), (0x13E, "WhitePoint"),
    (0x13F, "PrimaryChromaticities"), (0x140, "ColorMap"), (0x141, "HalftoneHints"), (0x142, "TileWidth"),
    (0x143, "TileLength"), (0x144, "TileOffsets"), (0x145, "TileByteCounts"), (0x146, "BadFaxLines"),
    (0x147, "CleanFaxData"), (0x148, "ConsecutiveBadFaxLines"), (0x14A, "SubIFDs"), (0x14C, "InkSet"),
    (0x14D, "InkNames"), (0x14E, "NumberOfInks"), (0x150, "DotRange"), (0x151, "TargetPrinter"),
    (0x152, "ExtraSamples"), (0x153, "SampleFormat"), (0x154, "SMinSampleValue"), (0x155, "SMaxSampleValue"),
    (0x156, "TransferRange"), (0x157, "ClipPath"), (0x158, "XClipPathUnits"), (0x159, "YClipPathUnits"),
    (0x15A, "Indexed"), (0x15B, "JPEGTables"), (0x15F, "OPIProxy"), (0x190, "GlobalParametersIFD"),
    (0x191, "ProfileType"), (0x192, "FaxProfile"), (0x193, "CodingMethods"), (0x194, "VersionYear"),
    (0x195, "ModeNumber"), (0x1B1, "Decode"), (0x1B2, "DefaultImageColor"), (0x1B3, "T82Options"),
    (0x200, "JPEGProc"), (0x201, "JPEGInterchangeFormat"), (0x202, "JPEGInterchangeFormatLength"),
    (0x203, "JPEGRestartInterval"), (0x205, "JPEGLosslessPredictors"), (0x206, "JPEGPointTransforms"),
    (0x207, "JPEGQTables"), (0x208, "JPEGDCTables"), (0x209, "JPEGACTables"), (0x211, "YCbCrCoefficients"),
    (0x212, "YCbCrSubSampling"), (0x213, "YCbCrPositioning"), (0x214, "ReferenceBlackWhite"),
    (0x22F, "StripRowCounts"), (0x2BC, "XMP"), (0x4746, "Rating"), (0x4747, "RatingPercent2"), (0x4749, "RatingPercent"),
    (0x7000, "SonyRawFileType"), (0x800D, "ImageID"), (0x80A3, "WangTag1"), (0x80A4, "WangAnnotation"),
    (0x80E3, "WangTag3"), (0x80E5, "WangTag4"), (0x828D, "CFARepeatPatternDim"), (0x828E, "CFAPattern"),
    (0x828F, "BatteryLevel"), (0x8298, "Copyright"), (0x830E, "ModelPixelScaleTag"), (0x83BB, "IPTC-NAA"),
    (0x8480, "IntergraphMatrixTag"), (0x8482, "ModelTiepointTag"), (0x85D8, "ModelTransformationTag"),
    (0x8649, "PhotoshopImageResources"), (0x8769, "ExifIFDPointer"), (0x8773, "InterColorProfile"),
    (0x87AF, "GeoKeyDirectoryTag"), (0x87B0, "GeoDoubleParamsTag"), (0x87B1, "GeoAsciiParamsTag"),
    (0x8825, "GPSInfoIFDPointer"), (0x935C, "ImageSourceData"), (0x9C9B, "XPTitle"), (0x9C9C, "XPComment"),
    (0x9C9D, "XPAuthor"), (0x9C9E, "XPKeywords"), (0x9C9F, "XPSubject"), (0xA480, "GDALMetadata"),
    (0xA481, "GDALNoData"), (0xC4A5, "PrintImageMatching"), (0xC612, "DNGVersion"), (0xC613, "DNGBackwardVersion"),
    (0xC614, "UniqueCameraModel"), (0xC615, "LocalizedCameraModel"), (0xC616, "CFAPlaneColor"), (0xC617, "CFALayout"),
    (0xC618, "LinearizationTable"), (0xC619, "BlackLevelRepeatDim"), (0xC61A, "BlackLevel"),
    (0xC61B, "BlackLevelDeltaH"), (0xC61C, "BlackLevelDeltaV"), (0xC61D, "WhiteLevel"), (0xC61E, "DefaultScale"),
    (0xC61F, "DefaultCropOrigin"), (0xC620, "DefaultCropSize"), (0xC621, "ColorMatrix1"), (0xC622, "ColorMatrix2"),
    (0xC623, "CameraCalibration1"), (0xC624, "CameraCalibration2"), (0xC625, "ReductionMatrix1"),
    (0xC626, "ReductionMatrix2"), (0xC627, "AnalogBalance"), (0xC628, "AsShotNeutral"), (0xC629, "AsShotWhiteXY"),
    (0xC62A, "BaselineExposure"), (0xC62B, "BaselineNoise"), (0xC62C, "BaselineSharpness"), (0xC62D, "BayerGreenSplit"),
    (0xC62E, "LinearResponseLimit"), (0xC62F, "CameraSerialNumber"), (0xC630, "LensInfo"), (0xC631, "ChromaBlurRadius"),
    (0xC632, "AntiAliasStrength"), (0xC633, "ShadowScale"), (0xC634, "DNGPrivateData"), (0xC635, "MakerNoteSafety"),
    (0xC65A, "CalibrationIlluminant1"), (0xC65B, "CalibrationIlluminant2"), (0xC65C, "BestQualityScale"),
    (0xC65D, "RawDataUniqueID"), (0xC68B, "OriginalRawFileName"), (0xC68C, "OriginalRawFileData"),
    (0xC68D, "ActiveArea"), (0xC68E, "MaskedAreas"), (0xC68F, "AsShotICCProfile"), (0xC690, "AsShotPreProfileMatrix"),
    (0xC691, "CurrentICCProfile"), (0xC692, "CurrentPreProfileMatrix"), (0xC6BF, "ColorimetricReference"),
    (0xC6C5, "SRawType"), (0xC6D2, "PanasonicTitle"), (0xC6D3, "PanasonicTitle2"), (0xC6F3, "CameraCalibrationSignature"),
    (0xC6F4, "ProfileCalibrationSignature"), (0xC6F5, "ExtraCameraProfiles"), (0xC6F6, "AsShotProfileName"),
    (0xC6F7, "NoiseReductionApplied"), (0xC6F8, "ProfileName"), (0xC6F9, "ProfileHueSatMapDims"),
    (0xC6FA, "ProfileHueSatMapData1"), (0xC6FB, "ProfileHueSatMapData2"), (0xC6FC, "ProfileToneCurve"),
    (0xC6FD, "ProfileEmbedPolicy"), (0xC6FE, "ProfileCopyright"), (0xC714, "ForwardMatrix1"), (0xC715, "ForwardMatrix2"),
    (0xC716, "PreviewApplicationName"), (0xC717, "PreviewApplicationVersion"), (0xC718, "PreviewSettingsName"),
    (0xC719, "PreviewSettingsDigest"), (0xC71A, "PreviewColorSpace"), (0xC71B, "PreviewDateTime"),
    (0xC71C, "RawImageDigest"), (0xC71D, "OriginalRawFileDigest"), (0xC71E, "SubTileBlockSize"),
    (0xC71F, "RowInterleaveFactor"), (0xC725, "ProfileLookTableDims"), (0xC726, "ProfileLookTableData"),
    (0xC740, "OpcodeList1"), (0xC741, "OpcodeList2"), (0xC74E, "OpcodeList3"), (0xC761, "NoiseProfile"),
    (0xC763, "TimeCodes"), (0xC764, "FrameRate"), (0xC772, "TStop"), (0xC789, "ReelName"),
    (0xC791, "OriginalDefaultFinalSize"), (0xC792, "OriginalBestQualityFinalSize"), (0xC793, "OriginalDefaultCropSize"),
    (0xC7A1, "CameraLabel"), (0xC7A3, "ProfileHueSatMapEncoding"), (0xC7A4, "ProfileLookTableEncoding"),
    (0xC7A5, "BaselineExposureOffset"), (0xC7A6, "DefaultBlackRender"), (0xC7A7, "NewRawImageDigest"),
    (0xC7A8, "RawToPreviewGain"), (0xC7B5, "DefaultUserCrop"), (0xC7E9, "DepthFormat"), (0xC7EA, "DepthNear"),
    (0xC7EB, "DepthFar"), (0xC7EC, "DepthUnits"), (0xC7ED, "DepthMeasureType"), (0xC7EE, "EnhanceParams"),
    (0xCD2D, "ProfileGainTableMap"), (0xCD2E, "SemanticName"), (0xCD30, "SemanticInstanceID"),
    (0xCD31, "CalibrationIlluminant3"), (0xCD32, "CameraCalibration3"), (0xCD33, "ColorMatrix3"),
    (0xCD34, "ForwardMatrix3"), (0xCD35, "IlluminantData1"), (0xCD36, "IlluminantData2"), (0xCD37, "IlluminantData3"),
    (0xCD38, "MaskSubArea"), (0xCD39, "ProfileHueSatMapData3"), (0xCD3A, "ReductionMatrix3"),
    (0xCD3B, "RGBTables"), (0xCD3F, "ProfileGainTableMap2"), (0xCD40, "JUMBF"), (0xCD41, "ColumnInterleaveFactor"),
    (0xCD43, "ImageSequenceInfo"), (0xCD44, "ImageStats"), (0xCD46, "ProfileDynamicRange"),
    (0xCD47, "ProfileGroupName"), (0xCD48, "JXLDistance"), (0xCD49, "JXLEffort"), (0xCD4A, "JXLDecodeSpeed"),
];

pub const EXIF: &[(u16, &str)] = &[
    (0x829A, "ExposureTime"), (0x829D, "FNumber"), (0x8822, "ExposureProgram"), (0x8824, "SpectralSensitivity"),
    (0x8827, "ISOSpeedRatings"), (0x8828, "OECF"), (0x8830, "SensitivityType"), (0x8831, "StandardOutputSensitivity"),
    (0x8832, "RecommendedExposureIndex"), (0x8833, "ISOSpeed"), (0x8834, "ISOSpeedLatitudeyyy"),
    (0x8835, "ISOSpeedLatitudezzz"), (0x882A, "TimeZoneOffset"), (0x882B, "SelfTimerMode"), (0x9000, "ExifVersion"),
    (0x9003, "DateTimeOriginal"), (0x9004, "DateTimeDigitized"), (0x9009, "GooglePlusUploadCode"),
    (0x9010, "OffsetTime"), (0x9011, "OffsetTimeOriginal"), (0x9012, "OffsetTimeDigitized"),
    (0x9101, "ComponentsConfiguration"), (0x9102, "CompressedBitsPerPixel"), (0x9201, "ShutterSpeedValue"),
    (0x9202, "ApertureValue"), (0x9203, "BrightnessValue"), (0x9204, "ExposureBiasValue"), (0x9205, "MaxApertureValue"),
    (0x9206, "SubjectDistance"), (0x9207, "MeteringMode"), (0x9208, "LightSource"), (0x9209, "Flash"),
    (0x920A, "FocalLength"), (0x920B, "FlashEnergy"), (0x920C, "SpatialFrequencyResponse"), (0x920D, "Noise"),
    (0x920E, "FocalPlaneXResolution"), (0x920F, "FocalPlaneYResolution"), (0x9210, "FocalPlaneResolutionUnit"),
    (0x9211, "ImageNumber"), (0x9212, "SecurityClassification"), (0x9213, "ImageHistory"), (0x9214, "SubjectArea"),
    (0x9215, "ExposureIndex"), (0x9216, "TIFF-EPStandardID"), (0x9217, "SensingMethod"), (0x927C, "MakerNote"),
    (0x9286, "UserComment"), (0x9290, "SubSecTime"), (0x9291, "SubSecTimeOriginal"), (0x9292, "SubSecTimeDigitized"),
    (0x9400, "AmbientTemperature"), (0x9401, "Humidity"), (0x9402, "Pressure"), (0x9403, "WaterDepth"),
    (0x9404, "Acceleration"), (0x9405, "CameraElevationAngle"), (0xA000, "FlashpixVersion"), (0xA001, "ColorSpace"),
    (0xA002, "PixelXDimension"), (0xA003, "PixelYDimension"), (0xA004, "RelatedSoundFile"),
    (0xA005, "InteroperabilityIFDPointer"), (0xA20B, "FlashEnergy"), (0xA20C, "SpatialFrequencyResponse"),
    (0xA20E, "FocalPlaneXResolution"), (0xA20F, "FocalPlaneYResolution"), (0xA210, "FocalPlaneResolutionUnit"),
    (0xA214, "SubjectLocation"), (0xA215, "ExposureIndex"), (0xA217, "SensingMethod"), (0xA300, "FileSource"),
    (0xA301, "SceneType"), (0xA302, "CFAPattern"), (0xA401, "CustomRendered"), (0xA402, "ExposureMode"),
    (0xA403, "WhiteBalance"), (0xA404, "DigitalZoomRatio"), (0xA405, "FocalLengthIn35mmFilm"),
    (0xA406, "SceneCaptureType"), (0xA407, "GainControl"), (0xA408, "Contrast"), (0xA409, "Saturation"),
    (0xA40A, "Sharpness"), (0xA40B, "DeviceSettingDescription"), (0xA40C, "SubjectDistanceRange"),
    (0xA420, "ImageUniqueID"), (0xA430, "CameraOwnerName"), (0xA431, "BodySerialNumber"), (0xA432, "LensSpecification"),
    (0xA433, "LensMake"), (0xA434, "LensModel"), (0xA435, "LensSerialNumber"), (0xA436, "ImageTitle"),
    (0xA437, "Photographer"), (0xA438, "ImageEditor"), (0xA439, "CameraFirmware"), (0xA43A, "RAWDevelopingSoftware"),
    (0xA43B, "ImageEditingSoftware"), (0xA43C, "MetadataEditingSoftware"), (0xA460, "CompositeImage"),
    (0xA461, "SourceImageNumberOfCompositeImage"), (0xA462, "SourceExposureTimesOfCompositeImage"),
    (0xA500, "Gamma"), (0xEA1C, "Padding"), (0xEA1D, "OffsetSchema"), (0xFDE8, "OwnerName"), (0xFDE9, "SerialNumber"),
    (0xFDEA, "Lens"),
];

pub const GPS: &[(u16, &str)] = &[
    (0x0, "GPSVersionID"), (0x1, "GPSLatitudeRef"), (0x2, "GPSLatitude"), (0x3, "GPSLongitudeRef"),
    (0x4, "GPSLongitude"), (0x5, "GPSAltitudeRef"), (0x6, "GPSAltitude"), (0x7, "GPSTimeStamp"),
    (0x8, "GPSSatellites"), (0x9, "GPSStatus"), (0xA, "GPSMeasureMode"), (0xB, "GPSDOP"), (0xC, "GPSSpeedRef"),
    (0xD, "GPSSpeed"), (0xE, "GPSTrackRef"), (0xF, "GPSTrack"), (0x10, "GPSImgDirectionRef"),
    (0x11, "GPSImgDirection"), (0x12, "GPSMapDatum"), (0x13, "GPSDestLatitudeRef"), (0x14, "GPSDestLatitude"),
    (0x15, "GPSDestLongitudeRef"), (0x16, "GPSDestLongitude"), (0x17, "GPSDestBearingRef"), (0x18, "GPSDestBearing"),
    (0x19, "GPSDestDistanceRef"), (0x1A, "GPSDestDistance"), (0x1B, "GPSProcessingMethod"),
    (0x1C, "GPSAreaInformation"), (0x1D, "GPSDateStamp"), (0x1E, "GPSDifferential"), (0x1F, "GPSHPositioningError"),
];

pub const INTEROP: &[(u16, &str)] = &[
    (0x1, "InteroperabilityIndex"), (0x2, "InteroperabilityVersion"), (0x1000, "RelatedImageFileFormat"),
    (0x1001, "RelatedImageWidth"), (0x1002, "RelatedImageLength"),
];

pub fn lookup(table: &[(u16, &'static str)], tag: u16) -> Option<&'static str> {
    table.iter().find(|(t, _)| *t == tag).map(|(_, n)| *n)
}

pub fn enum_name(table: &[(i64, &'static str)], v: i64) -> String {
    match table.iter().find(|(k, _)| *k == v) {
        Some((_, n)) => (*n).to_string(),
        None => crate::i18n::tf!("Unknown ({v})"),
    }
}

pub const COMPRESSION: &[(i64, &str)] = &[
    (1, "Uncompressed"), (2, "CCITT 1D"), (3, "T4/Group 3 Fax"), (4, "T6/Group 4 Fax"), (5, "LZW"),
    (6, "JPEG (old-style)"), (7, "JPEG"), (8, "Adobe Deflate"), (9, "JBIG B&W"), (10, "JBIG Color"),
    (99, "JPEG"), (262, "Kodak 262"), (32766, "Next"), (32767, "Sony ARW Compressed"), (32769, "Packed RAW"),
    (32770, "Samsung SRW Compressed"), (32771, "CCIRLEW"), (32772, "Samsung SRW Compressed 2"), (32773, "PackBits"),
    (32809, "Thunderscan"), (32867, "Kodak KDC Compressed"), (32895, "IT8CTPAD"), (32896, "IT8LW"),
    (32897, "IT8MP"), (32898, "IT8BL"), (32908, "PixarFilm"), (32909, "PixarLog"), (32946, "Deflate"),
    (32947, "DCS"), (33003, "Aperio JPEG 2000 YCbCr"), (33005, "Aperio JPEG 2000 RGB"), (34661, "JBIG"),
    (34676, "SGILog"), (34677, "SGILog24"), (34712, "JPEG 2000"), (34713, "Nikon NEF Compressed"),
    (34715, "JBIG2 TIFF FX"), (34718, "MDI Binary Level Codec"), (34719, "MDI Progressive Transform Codec"),
    (34720, "MDI Vector"), (34887, "ESRI Lerc"), (34892, "Lossy JPEG"), (34925, "LZMA2"), (34926, "Zstd (old)"),
    (34927, "WebP (old)"), (34933, "PNG"), (34934, "JPEG XR"), (50000, "Zstd"), (50001, "WebP"), (50002, "JPEG XL"),
    (52546, "JPEG XL (DNG)"), (65000, "Kodak DCR Compressed"), (65535, "Pentax PEF Compressed"),
];
pub const PHOTOMETRIC: &[(i64, &str)] = &[
    (0, "WhiteIsZero"), (1, "BlackIsZero"), (2, "RGB"), (3, "RGB Palette"), (4, "Transparency Mask"), (5, "CMYK"),
    (6, "YCbCr"), (8, "CIELab"), (9, "ICCLab"), (10, "ITULab"), (32803, "Color Filter Array"), (32844, "Pixar LogL"),
    (32845, "Pixar LogLuv"), (32892, "Sequential Color Filter"), (34892, "Linear Raw"), (51177, "Depth Map"),
    (52527, "Semantic Mask"),
];
pub const ORIENTATION: &[(i64, &str)] = &[
    (1, "Horizontal (normal)"), (2, "Mirror horizontal"), (3, "Rotate 180"), (4, "Mirror vertical"),
    (5, "Mirror horizontal and rotate 270 CW"), (6, "Rotate 90 CW"), (7, "Mirror horizontal and rotate 90 CW"),
    (8, "Rotate 270 CW"),
];
pub const RESOLUTION_UNIT: &[(i64, &str)] = &[(1, "None"), (2, "inches"), (3, "cm"), (4, "mm"), (5, "µm")];
pub const PLANAR: &[(i64, &str)] = &[(1, "Chunky"), (2, "Planar")];
pub const YCBCR_POS: &[(i64, &str)] = &[(1, "Centered"), (2, "Co-sited")];
pub const EXPOSURE_PROGRAM: &[(i64, &str)] = &[
    (0, "Not defined"), (1, "Manual"), (2, "Program AE"), (3, "Aperture-priority AE"), (4, "Shutter speed priority AE"),
    (5, "Creative (slow speed)"), (6, "Action (high speed)"), (7, "Portrait"), (8, "Landscape"), (9, "Bulb"),
];
pub const METERING: &[(i64, &str)] = &[
    (0, "Unknown"), (1, "Average"), (2, "Center-weighted average"), (3, "Spot"), (4, "Multi-spot"),
    (5, "Multi-segment"), (6, "Partial"), (255, "Other"),
];
pub const LIGHT_SOURCE: &[(i64, &str)] = &[
    (0, "Unknown"), (1, "Daylight"), (2, "Fluorescent"), (3, "Tungsten (incandescent)"), (4, "Flash"),
    (9, "Fine weather"), (10, "Cloudy weather"), (11, "Shade"), (12, "Daylight fluorescent (D 5700 - 7100K)"),
    (13, "Day white fluorescent (N 4600 - 5500K)"), (14, "Cool white fluorescent (W 3800 - 4500K)"),
    (15, "White fluorescent (WW 3250 - 3800K)"), (16, "Warm white fluorescent (L 2600 - 3250K)"),
    (17, "Standard light A"), (18, "Standard light B"), (19, "Standard light C"), (20, "D55"), (21, "D65"),
    (22, "D75"), (23, "D50"), (24, "ISO studio tungsten"), (255, "Other"),
];
pub const COLOR_SPACE: &[(i64, &str)] =
    &[(1, "sRGB"), (2, "Adobe RGB"), (0xFFFD, "Wide Gamut RGB"), (0xFFFE, "ICC Profile"), (0xFFFF, "Uncalibrated")];
pub const SENSING: &[(i64, &str)] = &[
    (1, "Not defined"), (2, "One-chip color area"), (3, "Two-chip color area"), (4, "Three-chip color area"),
    (5, "Color sequential area"), (7, "Trilinear"), (8, "Color sequential linear"),
];
pub const CUSTOM_RENDERED: &[(i64, &str)] =
    &[(0, "Normal"), (1, "Custom"), (2, "HDR (no original saved)"), (3, "HDR (original saved)"), (4, "Original (for HDR)"), (6, "Panorama"), (7, "Portrait HDR"), (8, "Portrait")];
pub const EXPOSURE_MODE: &[(i64, &str)] = &[(0, "Auto"), (1, "Manual"), (2, "Auto bracket")];
pub const WHITE_BALANCE: &[(i64, &str)] = &[(0, "Auto"), (1, "Manual")];
pub const SCENE_CAPTURE: &[(i64, &str)] = &[(0, "Standard"), (1, "Landscape"), (2, "Portrait"), (3, "Night"), (4, "Other")];
pub const GAIN: &[(i64, &str)] = &[(0, "None"), (1, "Low gain up"), (2, "High gain up"), (3, "Low gain down"), (4, "High gain down")];
pub const CONTRAST: &[(i64, &str)] = &[(0, "Normal"), (1, "Low"), (2, "High")];
pub const SHARPNESS: &[(i64, &str)] = &[(0, "Normal"), (1, "Soft"), (2, "Hard")];
pub const DISTANCE_RANGE: &[(i64, &str)] = &[(0, "Unknown"), (1, "Macro"), (2, "Close"), (3, "Distant")];
pub const SENSITIVITY_TYPE: &[(i64, &str)] = &[
    (0, "Unknown"), (1, "Standard output sensitivity (SOS)"), (2, "Recommended exposure index (REI)"), (3, "ISO speed"),
    (4, "SOS and REI"), (5, "SOS and ISO speed"), (6, "REI and ISO speed"), (7, "SOS, REI and ISO speed"),
];
pub const COMPOSITE: &[(i64, &str)] =
    &[(0, "Unknown"), (1, "Not a composite image"), (2, "General composite image"), (3, "Composite image captured while shooting")];
pub const FILE_SOURCE: &[(i64, &str)] =
    &[(0, "Others"), (1, "Film scanner"), (2, "Reflection print scanner"), (3, "Digital still camera")];
pub const SUBFILE: &[(i64, &str)] = &[(0, "Full-resolution image"), (1, "Reduced-resolution image"), (2, "Single page of multi-page image"), (3, "Single page of multi-page reduced-resolution image"), (4, "Transparency mask"), (5, "Transparency mask of reduced-resolution image"), (6, "Transparency mask of multi-page image"), (7, "Transparency mask of reduced-resolution multi-page image"), (8, "Depth map"), (16, "Enhanced image data")];
pub const PREDICTOR: &[(i64, &str)] = &[(1, "None"), (2, "Horizontal differencing"), (3, "Floating point")];
pub const SAMPLE_FORMAT: &[(i64, &str)] = &[(1, "Unsigned integer"), (2, "Two's complement signed integer"), (3, "IEEE floating point"), (4, "Undefined")];
pub const EXTRA_SAMPLES: &[(i64, &str)] = &[(0, "Unspecified"), (1, "Associated alpha"), (2, "Unassociated alpha")];
pub const FILL_ORDER: &[(i64, &str)] = &[(1, "Normal"), (2, "Reversed")];
pub const THRESHOLDING: &[(i64, &str)] = &[(1, "No dithering or halftoning"), (2, "Ordered dither or halftone"), (3, "Error diffusion")];
pub const INK_SET: &[(i64, &str)] = &[(1, "CMYK"), (2, "Not CMYK")];
pub const CFA_COLOURS: &[&str] = &["Red", "Green", "Blue", "Cyan", "Magenta", "Yellow", "White"];
