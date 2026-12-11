//! Maker notes: each maker's own layout (header, byte order, what offsets count from) and the tag names that are
//! publicly documented. Written as our own tables; unnamed tags are shown by number with their raw values.

pub type Names = &'static [(u16, &'static str)];

/// A numeric array inside one tag (Canon's camera settings, for one), shown as its own table of named positions.
pub struct Arr {
    pub tag: u16,
    pub title: &'static str,
    pub names: Names,
}

pub struct Maker {
    pub name: &'static str,
    pub tags: Names,
    pub arrays: &'static [Arr],
    /// Tags whose value is another IFD (Olympus' Equipment, Nikon's preview): (tag, title, names; empty for TIFF's).
    pub subs: &'static [(u16, &'static str, Names)],
}

/// Where a maker note's IFD is and what its offsets count from (absolute positions in the TIFF data).
pub struct Found {
    pub maker: &'static Maker,
    pub ifd: usize,
    pub base: usize,
    pub le: bool,
    pub how: String,
    pub named: bool,
}

const EMPTY: Names = &[];

pub static CANON: Maker = Maker {
    name: "Canon",
    tags: &[
        (0x1, "CanonCameraSettings"), (0x2, "CanonFocalLength"), (0x3, "CanonFlashInfo"), (0x4, "CanonShotInfo"),
        (0x5, "CanonPanorama"), (0x6, "CanonImageType"), (0x7, "CanonFirmwareVersion"), (0x8, "FileNumber"),
        (0x9, "OwnerName"), (0xA, "UnknownD30"), (0xC, "SerialNumber"), (0xD, "CanonCameraInfo"), (0xE, "CanonFileLength"),
        (0xF, "CustomFunctions"), (0x10, "CanonModelID"), (0x11, "MovieInfo"), (0x12, "CanonAFInfo"),
        (0x13, "ThumbnailImageValidArea"), (0x15, "SerialNumberFormat"), (0x1A, "SuperMacro"), (0x1C, "DateStampMode"),
        (0x1D, "MyColors"), (0x1E, "FirmwareRevision"), (0x23, "Categories"), (0x24, "FaceDetect1"), (0x25, "FaceDetect2"),
        (0x26, "CanonAFInfo2"), (0x27, "ContrastInfo"), (0x28, "ImageUniqueID"), (0x2F, "FaceDetect3"), (0x35, "TimeInfo"),
        (0x38, "BatteryType"), (0x3C, "AFInfo3"), (0x81, "RawDataOffset"), (0x83, "OriginalDecisionDataOffset"),
        (0x90, "CustomFunctions1D"), (0x91, "PersonalFunctions"), (0x92, "PersonalFunctionValues"), (0x93, "CanonFileInfo"),
        (0x94, "AFPointsInFocus1D"), (0x95, "LensModel"), (0x96, "InternalSerialNumber"), (0x97, "DustRemovalData"),
        (0x98, "CropInfo"), (0x99, "CustomFunctions2"), (0x9A, "AspectInfo"), (0xA0, "ProcessingInfo"),
        (0xA1, "ToneCurveTable"), (0xA2, "SharpnessTable"), (0xA3, "SharpnessFreqTable"), (0xA4, "WhiteBalanceTable"),
        (0xA9, "ColorBalance"), (0xAA, "MeasuredColor"), (0xAE, "ColorTemperature"), (0xB0, "CanonFlags"),
        (0xB1, "ModifiedInfo"), (0xB2, "ToneCurveMatching"), (0xB3, "WhiteBalanceMatching"), (0xB4, "ColorSpace"),
        (0xB6, "PreviewImageInfo"), (0xD0, "VRDOffset"), (0xE0, "SensorInfo"), (0x4001, "ColorData"), (0x4002, "CRWParam"),
        (0x4003, "ColorInfo"), (0x4005, "Flavor"), (0x4008, "PictureStyleUserDef"), (0x4009, "PictureStylePC"),
        (0x4010, "CustomPictureStyleFileName"), (0x4013, "AFMicroAdj"), (0x4015, "VignettingCorr"),
        (0x4016, "VignettingCorr2"), (0x4018, "LightingOpt"), (0x4019, "LensInfo"), (0x4020, "AmbienceInfo"),
        (0x4021, "MultiExp"), (0x4024, "FilterInfo"), (0x4025, "HDRInfo"), (0x4028, "AFConfig"),
    ],
    arrays: &[
        Arr {
            tag: 0x1,
            title: "Canon camera settings",
            names: &[
                (0, "Size in bytes"), (1, "MacroMode"), (2, "SelfTimer"), (3, "Quality"), (4, "CanonFlashMode"),
                (5, "ContinuousDrive"), (7, "FocusMode"), (9, "RecordMode"), (10, "CanonImageSize"), (11, "EasyMode"),
                (12, "DigitalZoom"), (13, "Contrast"), (14, "Saturation"), (15, "Sharpness"), (16, "CameraISO"),
                (17, "MeteringMode"), (18, "FocusRange"), (19, "AFPoint"), (20, "CanonExposureMode"), (22, "LensType"),
                (23, "MaxFocalLength"), (24, "MinFocalLength"), (25, "FocalUnits"), (26, "MaxAperture"),
                (27, "MinAperture"), (28, "FlashActivity"), (29, "FlashBits"), (32, "FocusContinuous"),
                (33, "AESetting"), (34, "ImageStabilization"), (35, "DisplayAperture"), (36, "ZoomSourceWidth"),
                (37, "ZoomTargetWidth"), (39, "SpotMeteringMode"), (40, "PhotoEffect"), (41, "ManualFlashOutput"),
                (42, "ColorTone"), (46, "SRAWQuality"),
            ],
        },
        Arr { tag: 0x2, title: "Canon focal length", names: &[(0, "FocalType"), (1, "FocalLength"), (2, "FocalPlaneXSize"), (3, "FocalPlaneYSize")] },
        Arr {
            tag: 0x4,
            title: "Canon shot info",
            names: &[
                (0, "Size in bytes"), (1, "AutoISO"), (2, "BaseISO"), (3, "MeasuredEV"), (4, "TargetAperture"),
                (5, "TargetExposureTime"), (6, "ExposureCompensation"), (7, "WhiteBalance"), (8, "SlowShutter"),
                (9, "SequenceNumber"), (10, "OpticalZoomCode"), (12, "CameraTemperature"), (13, "FlashGuideNumber"),
                (14, "AFPointsInFocus"), (15, "FlashExposureComp"), (16, "AutoExposureBracketing"), (17, "AEBBracketValue"),
                (18, "ControlMode"), (19, "FocusDistanceUpper"), (20, "FocusDistanceLower"), (21, "FNumber"),
                (22, "ExposureTime"), (23, "MeasuredEV2"), (24, "BulbDuration"), (26, "CameraType"), (27, "AutoRotate"),
                (28, "NDFilter"), (29, "SelfTimer2"), (33, "FlashOutput"),
            ],
        },
    ],
    subs: &[],
};

pub static NIKON: Maker = Maker {
    name: "Nikon",
    tags: &[
        (0x1, "MakerNoteVersion"), (0x2, "ISO"), (0x3, "ColorMode"), (0x4, "Quality"), (0x5, "WhiteBalance"),
        (0x6, "Sharpness"), (0x7, "FocusMode"), (0x8, "FlashSetting"), (0x9, "FlashType"), (0xB, "WhiteBalanceFineTune"),
        (0xC, "WB_RBLevels"), (0xD, "ProgramShift"), (0xE, "ExposureDifference"), (0xF, "ISOSelection"),
        (0x10, "DataDump"), (0x11, "PreviewIFD"), (0x12, "FlashExposureComp"), (0x13, "ISOSetting"),
        (0x14, "ColorBalanceA"), (0x16, "ImageBoundary"), (0x17, "ExternalFlashExposureComp"),
        (0x18, "FlashExposureBracketValue"), (0x19, "ExposureBracketValue"), (0x1A, "ImageProcessing"),
        (0x1B, "CropHiSpeed"), (0x1C, "ExposureTuning"), (0x1D, "SerialNumber"), (0x1E, "ColorSpace"), (0x1F, "VRInfo"),
        (0x20, "ImageAuthentication"), (0x21, "FaceDetect"), (0x22, "ActiveD-Lighting"), (0x23, "PictureControlData"),
        (0x24, "WorldTime"), (0x25, "ISOInfo"), (0x2A, "VignetteControl"), (0x2B, "DistortInfo"), (0x2C, "UnknownInfo"),
        (0x32, "UnknownInfo2"), (0x34, "ShutterMode"), (0x35, "HDRInfo"), (0x37, "MechanicalShutterCount"),
        (0x39, "LocationInfo"), (0x3D, "BlackLevel"), (0x3E, "ImageSizeRAW"), (0x80, "ImageAdjustment"), (0x81, "ToneComp"),
        (0x82, "AuxiliaryLens"), (0x83, "LensType"), (0x84, "Lens"), (0x85, "ManualFocusDistance"), (0x86, "DigitalZoom"),
        (0x87, "FlashMode"), (0x88, "AFInfo"), (0x89, "ShootingMode"), (0x8B, "LensFStops"), (0x8C, "ContrastCurve"),
        (0x8D, "ColorHue"), (0x8F, "SceneMode"), (0x90, "LightSource"), (0x91, "ShotInfo"), (0x92, "HueAdjustment"),
        (0x93, "NEFCompression"), (0x94, "Saturation"), (0x95, "NoiseReduction"), (0x96, "NEFLinearizationTable"),
        (0x97, "ColorBalance"), (0x98, "LensData"), (0x99, "RawImageCenter"), (0x9A, "SensorPixelSize"),
        (0x9C, "SceneAssist"), (0x9E, "RetouchHistory"), (0xA0, "SerialNumber"), (0xA2, "ImageDataSize"),
        (0xA5, "ImageCount"), (0xA6, "DeletedImageCount"), (0xA7, "ShutterCount"), (0xA8, "FlashInfo"),
        (0xA9, "ImageOptimization"), (0xAA, "Saturation"), (0xAB, "VariProgram"), (0xAC, "ImageStabilization"),
        (0xAD, "AFResponse"), (0xB0, "MultiExposure"), (0xB1, "HighISONoiseReduction"), (0xB3, "ToningEffect"),
        (0xB6, "PowerUpTime"), (0xB7, "AFInfo2"), (0xB8, "FileInfo"), (0xB9, "AFTune"), (0xBB, "RetouchInfo"),
        (0xBD, "PictureControlData"), (0xC3, "BarometerInfo"), (0xE00, "PrintIM"), (0xE01, "NikonCaptureData"),
        (0xE09, "NikonCaptureVersion"), (0xE0E, "NikonCaptureOffsets"), (0xE10, "NikonScan"),
        (0xE13, "NikonCaptureEditVersions"), (0xE1D, "NikonICCProfile"), (0xE1E, "NikonCaptureOutput"), (0xE22, "NEFBitDepth"),
    ],
    arrays: &[],
    subs: &[(0x11, "Nikon preview", EMPTY)],
};

/// Nikon's older types 1 and 2 use another numbering.
pub static NIKON_OLD: Maker = Maker {
    name: "Nikon",
    tags: &[
        (0x1, "Version"), (0x2, "ISOSetting"), (0x3, "ColorMode"), (0x4, "Quality"), (0x5, "WhiteBalance"),
        (0x6, "ImageSharpening"), (0x7, "FocusMode"), (0x8, "FlashSetting"), (0xF, "ISOSelection"), (0x10, "DataDump"),
        (0x11, "PreviewIFD"), (0x80, "ImageAdjustment"), (0x82, "Adapter"), (0x84, "Lens"), (0x85, "ManualFocusDistance"),
        (0x86, "DigitalZoom"), (0x88, "AFFocusPosition"), (0x8F, "SceneMode"), (0x92, "HueAdjustment"),
        (0x94, "Saturation"), (0x95, "NoiseReduction"), (0xE00, "PrintIM"),
    ],
    arrays: &[],
    subs: &[(0x11, "Nikon preview", EMPTY)],
};

pub static SONY: Maker = Maker {
    name: "Sony",
    tags: &[
        (0x102, "Quality"), (0x104, "FlashExposureComp"), (0x105, "Teleconverter"), (0x112, "WhiteBalanceFineTune"),
        (0x114, "CameraSettings"), (0x115, "WhiteBalance"), (0x116, "ExtraInfo"), (0xE00, "PrintIM"),
        (0x1000, "MultiBurstMode"), (0x1001, "MultiBurstImageWidth"), (0x1002, "MultiBurstImageHeight"),
        (0x1003, "Panorama"), (0x2001, "PreviewImage"), (0x2002, "Rating"), (0x2004, "Contrast"), (0x2005, "Saturation"),
        (0x2006, "Sharpness"), (0x2007, "Brightness"), (0x2008, "LongExposureNoiseReduction"),
        (0x2009, "HighISONoiseReduction"), (0x200A, "HDR"), (0x200B, "MultiFrameNoiseReduction"),
        (0x200E, "PictureEffect"), (0x200F, "SoftSkinEffect"), (0x2010, "Tag2010"), (0x2011, "VignettingCorrection"),
        (0x2012, "LateralChromaticAberration"), (0x2013, "DistortionCorrectionSetting"), (0x2014, "WBShiftABGM"),
        (0x2016, "AutoPortraitFramed"), (0x2017, "FlashAction"), (0x201A, "ElectronicFrontCurtainShutter"),
        (0x201B, "FocusMode"), (0x201C, "AFAreaModeSetting"), (0x201D, "FlexibleSpotPosition"),
        (0x201E, "AFPointSelected"), (0x2020, "AFPointsUsed"), (0x2021, "AFTracking"),
        (0x2022, "FocalPlaneAFPointsUsed"), (0x2023, "MultiFrameNREffect"), (0x2026, "WBShiftABGMPrecise"),
        (0x2027, "FocusLocation"), (0x2028, "VariableLowPassFilter"), (0x2029, "RAWFileType"),
        (0x202B, "PrioritySetInAWB"), (0x202C, "MeteringMode2"), (0x202D, "ExposureStandardAdjustment"),
        (0x202E, "Quality"), (0x202F, "PixelShiftInfo"), (0x3000, "ShotInfo"), (0x9050, "Tag9050"), (0x9400, "Tag9400"),
        (0x9402, "Tag9402"), (0x9403, "Tag9403"), (0x9404, "Tag9404"), (0x9405, "Tag9405"), (0x9406, "Tag9406"),
        (0x940A, "Tag940a"), (0x940C, "Tag940c"), (0x940E, "Tag940e"), (0xB000, "FileFormat"), (0xB001, "SonyModelID"),
        (0xB020, "CreativeStyle"), (0xB021, "ColorTemperature"), (0xB022, "ColorCompensationFilter"),
        (0xB023, "SceneMode"), (0xB024, "ZoneMatching"), (0xB025, "DynamicRangeOptimizer"), (0xB026, "ImageStabilization"),
        (0xB027, "LensID"), (0xB028, "MinoltaMakerNote"), (0xB029, "ColorMode"), (0xB02A, "LensSpec"),
        (0xB02B, "FullImageSize"), (0xB02C, "PreviewImageSize"), (0xB040, "Macro"), (0xB041, "ExposureMode"),
        (0xB042, "FocusMode"), (0xB043, "AFMode"), (0xB044, "AFIlluminator"), (0xB047, "JPEGQuality"),
        (0xB048, "FlashLevel"), (0xB049, "ReleaseMode"), (0xB04A, "SequenceNumber"), (0xB04B, "AntiBlur"),
        (0xB04E, "LongExposureNoiseReduction"), (0xB04F, "DynamicRangeOptimizer"), (0xB052, "IntelligentAuto"),
        (0xB054, "WhiteBalance"),
    ],
    arrays: &[],
    subs: &[],
};

pub static FUJIFILM: Maker = Maker {
    name: "Fujifilm",
    tags: &[
        (0x0, "Version"), (0x10, "InternalSerialNumber"), (0x1000, "Quality"), (0x1001, "Sharpness"),
        (0x1002, "WhiteBalance"), (0x1003, "Saturation"), (0x1004, "Contrast"), (0x1005, "ColorTemperature"),
        (0x1006, "Contrast"), (0x100A, "WhiteBalanceFineTune"), (0x100B, "NoiseReduction"),
        (0x100E, "HighISONoiseReduction"), (0x100F, "Clarity"), (0x1010, "FujiFlashMode"), (0x1011, "FlashExposureComp"),
        (0x1020, "Macro"), (0x1021, "FocusMode"), (0x1022, "AFMode"), (0x1023, "FocusPixel"), (0x102B, "PrioritySettings"),
        (0x102D, "FocusSettings"), (0x102E, "AFCSettings"), (0x1030, "SlowSync"), (0x1031, "PictureMode"),
        (0x1032, "ExposureCount"), (0x1033, "EXRAuto"), (0x1034, "EXRMode"), (0x1040, "ShadowTone"),
        (0x1041, "HighlightTone"), (0x1044, "DigitalZoom"), (0x1045, "LensModulationOptimizer"),
        (0x1047, "GrainEffectRoughness"), (0x1048, "ColorChromeEffect"), (0x1049, "BWAdjustment"), (0x104D, "CropMode"),
        (0x104E, "ColorChromeFXBlue"), (0x1050, "ShutterType"), (0x1100, "AutoBracketing"), (0x1101, "SequenceNumber"),
        (0x1103, "DriveSettings"), (0x1105, "PixelShiftShots"), (0x1106, "PixelShiftOffset"), (0x1201, "AdvancedFilter"),
        (0x1210, "ColorMode"), (0x1300, "BlurWarning"), (0x1301, "FocusWarning"), (0x1302, "ExposureWarning"),
        (0x1304, "GEImageSize"), (0x1400, "DynamicRange"), (0x1401, "FilmMode"), (0x1402, "DynamicRangeSetting"),
        (0x1403, "DevelopmentDynamicRange"), (0x1404, "MinFocalLength"), (0x1405, "MaxFocalLength"),
        (0x1406, "MaxApertureAtMinFocal"), (0x1407, "MaxApertureAtMaxFocal"), (0x140B, "AutoDynamicRange"),
        (0x1422, "ImageStabilization"), (0x1425, "SceneRecognition"), (0x1431, "Rating"), (0x1436, "ImageGeneration"),
        (0x1438, "ImageCount"), (0x1443, "DRangePriority"), (0x1444, "DRangePriorityAuto"), (0x1445, "DRangePriorityFixed"),
        (0x1446, "FlickerReduction"), (0x1447, "FujiModel"), (0x1448, "FujiModel2"), (0x3000, "RAFVersion"),
    ],
    arrays: &[],
    subs: &[],
};

pub static OLYMPUS: Maker = Maker {
    name: "Olympus / OM System",
    tags: &[
        (0x0, "MakerNoteVersion"), (0x100, "ThumbnailImage"), (0x104, "BodyFirmwareVersion"), (0x200, "SpecialMode"),
        (0x201, "Quality"), (0x202, "Macro"), (0x203, "BWMode"), (0x204, "DigitalZoom"), (0x205, "FocalPlaneDiagonal"),
        (0x206, "LensDistortionParams"), (0x207, "CameraType"), (0x208, "TextInfo"), (0x209, "CameraID"),
        (0x20B, "EpsonImageWidth"), (0x20C, "EpsonImageHeight"), (0x20D, "EpsonSoftware"), (0x280, "PreviewImage"),
        (0x300, "PreCaptureFrames"), (0x301, "WhiteBoard"), (0x302, "OneTouchWB"), (0x303, "WhiteBalanceBracket"),
        (0x304, "WhiteBalanceBias"), (0x401, "BlackLevel"), (0x403, "SceneMode"), (0x404, "SerialNumber"),
        (0x405, "Firmware"), (0xE00, "PrintIM"), (0xF00, "DataDump"), (0xF01, "DataDump2"), (0x1000, "ShutterSpeedValue"),
        (0x1001, "ISOValue"), (0x1002, "ApertureValue"), (0x1003, "BrightnessValue"), (0x1004, "FlashMode"),
        (0x1005, "FlashDevice"), (0x1006, "ExposureCompensation"), (0x1007, "SensorTemperature"),
        (0x1008, "LensTemperature"), (0x1009, "LightCondition"), (0x100A, "FocusRange"), (0x100B, "FocusMode"),
        (0x100C, "ManualFocusDistance"), (0x100D, "ZoomStepCount"), (0x100E, "FocusStepCount"), (0x100F, "Sharpness"),
        (0x1010, "FlashChargeLevel"), (0x1011, "ColorMatrix"), (0x1012, "BlackLevel"), (0x1015, "WhiteBalance"),
        (0x1017, "RedBalance"), (0x1018, "BlueBalance"), (0x1019, "ColorMatrixNumber"), (0x101A, "SerialNumber"),
        (0x1023, "FlashExposureComp"), (0x1026, "ExternalFlashBounce"), (0x1027, "ExternalFlashZoom"),
        (0x1028, "ExternalFlashMode"), (0x1029, "Contrast"), (0x102A, "SharpnessFactor"), (0x102B, "ColorControl"),
        (0x102C, "ValidBits"), (0x102D, "CoringFilter"), (0x102E, "OlympusImageWidth"), (0x102F, "OlympusImageHeight"),
        (0x1030, "SceneDetect"), (0x1031, "SceneArea"), (0x1033, "SceneDetectData"), (0x1034, "CompressionRatio"),
        (0x1035, "PreviewImageValid"), (0x1036, "PreviewImageStart"), (0x1037, "PreviewImageLength"), (0x1039, "AFResult"),
        (0x103A, "CCDScanMode"), (0x103B, "NoiseReduction"), (0x103C, "FocusStepInfinity"), (0x103D, "FocusStepNear"),
        (0x103E, "LightValueCenter"), (0x103F, "LightValuePeriphery"), (0x1040, "FieldCount"), (0x2010, "Equipment"),
        (0x2020, "CameraSettings"), (0x2030, "RawDevelopment"), (0x2031, "RawDev2"), (0x2040, "ImageProcessing"),
        (0x2050, "FocusInfo"), (0x3000, "RawInfo"), (0x4000, "MainInfo"),
    ],
    arrays: &[],
    subs: &[
        (
            0x2010,
            "Olympus equipment",
            &[
                (0x0, "EquipmentVersion"), (0x100, "CameraType2"), (0x101, "SerialNumber"), (0x102, "InternalSerialNumber"),
                (0x103, "FocalPlaneDiagonal"), (0x104, "BodyFirmwareVersion"), (0x201, "LensType"),
                (0x202, "LensSerialNumber"), (0x203, "LensModel"), (0x204, "LensFirmwareVersion"),
                (0x205, "MaxApertureAtMinFocal"), (0x206, "MaxApertureAtMaxFocal"), (0x207, "MinFocalLength"),
                (0x208, "MaxFocalLength"), (0x20A, "MaxAperture"), (0x301, "Extender"), (0x302, "ExtenderSerialNumber"),
                (0x303, "ExtenderModel"), (0x304, "ExtenderFirmwareVersion"), (0x403, "ConversionLens"),
                (0x1000, "FlashType"), (0x1001, "FlashModel"), (0x1002, "FlashFirmwareVersion"), (0x1003, "FlashSerialNumber"),
            ],
        ),
        (
            0x2020,
            "Olympus camera settings",
            &[
                (0x0, "CameraSettingsVersion"), (0x100, "PreviewImageValid"), (0x101, "PreviewImageStart"),
                (0x102, "PreviewImageLength"), (0x200, "ExposureMode"), (0x201, "AELock"), (0x202, "MeteringMode"),
                (0x203, "ExposureShift"), (0x204, "NDFilter"), (0x300, "MacroMode"), (0x301, "FocusMode"),
                (0x302, "FocusProcess"), (0x303, "AFSearch"), (0x304, "AFAreas"), (0x305, "AFPointSelected"),
                (0x306, "AFFineTune"), (0x307, "AFFineTuneAdj"), (0x400, "FlashMode"), (0x401, "FlashExposureComp"),
                (0x500, "WhiteBalance2"), (0x501, "WhiteBalanceTemperature"), (0x502, "WhiteBalanceBracket"),
                (0x503, "CustomSaturation"), (0x504, "ModifiedSaturation"), (0x505, "ContrastSetting"),
                (0x506, "SharpnessSetting"), (0x507, "ColorSpace"), (0x509, "SceneMode"), (0x50A, "NoiseReduction"),
                (0x50B, "DistortionCorrection"), (0x50C, "ShadingCompensation"), (0x50D, "CompressionFactor"),
                (0x50F, "Gradation"), (0x520, "PictureMode"), (0x521, "PictureModeSaturation"),
                (0x522, "PictureModeHue"), (0x523, "PictureModeContrast"), (0x524, "PictureModeSharpness"),
                (0x525, "PictureModeBWFilter"), (0x526, "PictureModeTone"), (0x527, "NoiseFilter"),
                (0x600, "DriveMode"), (0x601, "PanoramaMode"), (0x603, "ImageQuality2"), (0x604, "ImageStabilization"),
                (0x900, "ManometerPressure"), (0x901, "ManometerReading"), (0x902, "ExtendedWBDetect"),
                (0x903, "LevelGaugeRoll"), (0x904, "LevelGaugePitch"),
            ],
        ),
    ],
};

pub static PANASONIC: Maker = Maker {
    name: "Panasonic",
    tags: &[
        (0x1, "ImageQuality"), (0x2, "FirmwareVersion"), (0x3, "WhiteBalance"), (0x7, "FocusMode"), (0xF, "AFAreaMode"),
        (0x1A, "ImageStabilization"), (0x1C, "MacroMode"), (0x1F, "ShootingMode"), (0x20, "Audio"), (0x21, "DataDump"),
        (0x23, "WhiteBalanceBias"), (0x24, "FlashBias"), (0x25, "InternalSerialNumber"), (0x26, "PanasonicExifVersion"),
        (0x28, "ColorEffect"), (0x29, "TimeSincePowerOn"), (0x2A, "BurstMode"), (0x2B, "SequenceNumber"),
        (0x2C, "ContrastMode"), (0x2D, "NoiseReduction"), (0x2E, "SelfTimer"), (0x30, "Rotation"), (0x31, "AFAssistLamp"),
        (0x32, "ColorMode"), (0x33, "BabyAge"), (0x34, "OpticalZoomMode"), (0x35, "ConversionLens"), (0x36, "TravelDay"),
        (0x39, "Contrast"), (0x3A, "WorldTimeLocation"), (0x3B, "TextStamp"), (0x3C, "ProgramISO"),
        (0x3D, "AdvancedSceneMode"), (0x3E, "TextStamp"), (0x3F, "FacesDetected"), (0x40, "Saturation"), (0x41, "Sharpness"),
        (0x42, "FilmMode"), (0x44, "ColorTempKelvin"), (0x45, "BracketSettings"), (0x46, "WBShiftAB"), (0x47, "WBShiftGM"),
        (0x48, "FlashCurtain"), (0x49, "LongExposureNoiseReduction"), (0x4B, "PanasonicImageWidth"),
        (0x4C, "PanasonicImageHeight"), (0x4D, "AFPointPosition"), (0x4E, "FaceDetInfo"), (0x51, "LensType"),
        (0x52, "LensSerialNumber"), (0x53, "AccessoryType"), (0x54, "AccessorySerialNumber"), (0x59, "Transform"),
        (0x5D, "IntelligentExposure"), (0x60, "LensFirmwareVersion"), (0x61, "FaceRecInfo"), (0x62, "FlashWarning"),
        (0x63, "RecognizedFaceFlags"), (0x65, "Title"), (0x66, "BabyName"), (0x67, "Location"), (0x69, "Country"),
        (0x6B, "State"), (0x6D, "City"), (0x6F, "Landmark"), (0x70, "IntelligentResolution"), (0x76, "MakerNoteVersion"),
        (0x77, "BurstSpeed"), (0x79, "IntelligentDRange"), (0x7C, "ClearRetouch"), (0x80, "City2"),
        (0x86, "ManometerPressure"), (0x89, "PhotoStyle"), (0x8A, "ShadingCompensation"), (0x8C, "AccelerometerZ"),
        (0x8D, "AccelerometerX"), (0x8E, "AccelerometerY"), (0x8F, "CameraOrientation"), (0x90, "RollAngle"),
        (0x91, "PitchAngle"), (0x93, "SweepPanoramaDirection"), (0x94, "SweepPanoramaFieldOfView"),
        (0x96, "TimerRecording"), (0x9D, "InternalNDFilter"), (0x9E, "HDR"), (0x9F, "ShutterType"),
        (0xA3, "ClearRetouchValue"), (0xAB, "TouchAE"), (0xAF, "TimeStamp"), (0xC4, "LensTypeMake"),
        (0xC5, "LensTypeModel"), (0xC6, "FocalLengthIn35mmFormat"), (0xE00, "PrintIM"), (0x8000, "MakerNoteVersion"),
        (0x8001, "SceneMode"), (0x8004, "WBRedLevel"), (0x8005, "WBGreenLevel"), (0x8006, "WBBlueLevel"),
        (0x8007, "FlashFired"), (0x8008, "TextStamp"), (0x8009, "TextStamp"), (0x8010, "BabyAge"), (0x8012, "Transform"),
    ],
    arrays: &[],
    subs: &[],
};

pub static PENTAX: Maker = Maker {
    name: "Pentax / Ricoh",
    tags: &[
        (0x0, "PentaxVersion"), (0x1, "PentaxModelType"), (0x2, "PreviewImageSize"), (0x3, "PreviewImageLength"),
        (0x4, "PreviewImageStart"), (0x5, "PentaxModelID"), (0x6, "Date"), (0x7, "Time"), (0x8, "Quality"),
        (0x9, "PentaxImageSize"), (0xB, "PictureMode"), (0xC, "FlashMode"), (0xD, "FocusMode"), (0xE, "AFPointSelected"),
        (0xF, "AFPointsInFocus"), (0x10, "FocusPosition"), (0x12, "ExposureTime"), (0x13, "FNumber"), (0x14, "ISO"),
        (0x16, "LightReading"), (0x17, "ExposureCompensation"), (0x18, "MeteringMode"), (0x19, "AutoBracketing"),
        (0x1A, "WhiteBalance"), (0x1B, "WhiteBalanceMode"), (0x1D, "FocalLength"), (0x1E, "DigitalZoom"),
        (0x1F, "Saturation"), (0x20, "Contrast"), (0x21, "Sharpness"), (0x22, "WorldTimeLocation"),
        (0x23, "HometownCity"), (0x24, "DestinationCity"), (0x25, "HometownDST"), (0x26, "DestinationDST"),
        (0x27, "DSPFirmwareVersion"), (0x28, "CPUFirmwareVersion"), (0x29, "FrameNumber"), (0x2D, "EffectiveLV"),
        (0x32, "ImageEditing"), (0x33, "PictureMode"), (0x34, "DriveMode"), (0x37, "ColorSpace"), (0x38, "ImageAreaOffset"),
        (0x39, "RawImageSize"), (0x3C, "AFPointsInFocus"), (0x3D, "DataScaling"), (0x3E, "PreviewImageBorders"),
        (0x3F, "LensRec"), (0x40, "SensitivityAdjust"), (0x41, "ImageEditCount"), (0x47, "CameraTemperature"),
        (0x48, "AELock"), (0x49, "NoiseReduction"), (0x4D, "FlashExposureComp"), (0x4F, "ImageTone"),
        (0x50, "ColorTemperature"), (0x5C, "ShakeReduction"), (0x5D, "ShutterCount"), (0x60, "FaceInfo"),
        (0x62, "RawDevelopmentProcess"), (0x67, "Hue"), (0x68, "AWBInfo"), (0x69, "DynamicRangeExpansion"),
        (0x6B, "TimeInfo"), (0x6C, "HighLowKeyAdj"), (0x6D, "ContrastHighlight"), (0x6E, "ContrastShadow"),
        (0x6F, "ContrastHighlightShadowAdj"), (0x70, "FineSharpness"), (0x71, "HighISONoiseReduction"),
        (0x72, "AFAdjustment"), (0x73, "MonochromeFilterEffect"), (0x74, "MonochromeToning"), (0x76, "FaceDetect"),
        (0x77, "FaceDetectFrameSize"), (0x79, "ShadowCorrection"), (0x7A, "ISOAutoParameters"), (0x7B, "CrossProcess"),
        (0x7D, "LensCorr"), (0x7E, "WhiteLevel"), (0x7F, "BleachBypassToning"), (0x80, "AspectRatio"),
        (0x82, "BlurControl"), (0x85, "HDR"), (0x87, "ShutterType"), (0x200, "BlackPoint"), (0x201, "WhitePoint"),
        (0x205, "ShotInfo"), (0x206, "AEInfo"), (0x207, "LensInfo"), (0x208, "FlashInfo"), (0x209, "AEMeteringSegments"),
        (0x20A, "FlashMeteringSegments"), (0x20B, "SlaveFlashMeteringSegments"), (0x20D, "WB_RGGBLevelsDaylight"),
        (0x20E, "WB_RGGBLevelsShade"), (0x20F, "WB_RGGBLevelsCloudy"), (0x210, "WB_RGGBLevelsTungsten"),
        (0x211, "WB_RGGBLevelsFluorescentD"), (0x212, "WB_RGGBLevelsFluorescentN"), (0x213, "WB_RGGBLevelsFluorescentW"),
        (0x214, "WB_RGGBLevelsFlash"), (0x215, "CameraInfo"), (0x216, "BatteryInfo"), (0x21B, "SaturationInfo"),
        (0x21D, "ColorMatrixA2"), (0x21E, "ColorMatrixB2"), (0x21F, "AFInfo"), (0x222, "ColorInfo"), (0x224, "EVStepInfo"),
        (0x226, "ShotInfo2"), (0x227, "FacePos"), (0x228, "FaceSize"), (0x229, "SerialNumber"), (0x22A, "FilterInfo"),
        (0x22B, "LevelInfo"), (0x22D, "WBLevels"), (0x22E, "Artist"), (0x22F, "Copyright"), (0x230, "FirmwareVersion"),
        (0x231, "ContrastDetectAFArea"), (0x235, "CrossProcessParams"), (0x23F, "LensInfo2"), (0x3FF, "UnknownInfo"),
    ],
    arrays: &[],
    subs: &[],
};

pub static APPLE: Maker = Maker {
    name: "Apple",
    tags: &[
        (0x1, "MakerNoteVersion"), (0x2, "AEMatrix"), (0x3, "RunTime"), (0x4, "AEStable"), (0x5, "AETarget"),
        (0x6, "AEAverage"), (0x7, "AFStable"), (0x8, "AccelerationVector"), (0xA, "HDRImageType"), (0xB, "BurstUUID"),
        (0xC, "FocusDistanceRange"), (0xF, "OISMode"), (0x11, "ContentIdentifier"), (0x14, "ImageCaptureType"),
        (0x15, "ImageUniqueID"), (0x17, "LivePhotoVideoIndex"), (0x19, "ImageProcessingFlags"), (0x1A, "QualityHint"),
        (0x1D, "LuminanceNoiseAmplitude"), (0x1F, "ImageCaptureRequestID"), (0x21, "HDRHeadroom"), (0x23, "SceneFlags"),
        (0x25, "SignalToNoiseRatioType"), (0x26, "SignalToNoiseRatio"), (0x2B, "PhotoIdentifier"),
        (0x2D, "FocusPosition"), (0x2F, "HDRGain"), (0x30, "AFMeasuredDepth"), (0x3D, "AFConfidence"),
        (0x3E, "ColorCorrectionMatrix"), (0x3F, "GreenGhostMitigationStatus"), (0x40, "SemanticStyle"),
        (0x41, "SemanticStyleRenderingVer"), (0x42, "SemanticStylePreset"),
    ],
    arrays: &[],
    subs: &[],
};

pub static SAMSUNG: Maker = Maker {
    name: "Samsung",
    tags: &[
        (0x1, "MakerNoteVersion"), (0x21, "PictureWizard"), (0x30, "LocalLocationName"), (0x31, "LocationName"),
        (0x35, "Preview"), (0x43, "CameraTemperature"), (0xA001, "FirmwareName"), (0xA002, "SerialNumber"),
        (0xA003, "LensType"), (0xA004, "LensFirmware"), (0xA005, "InternalLensSerialNumber"), (0xA010, "SensorAreas"),
        (0xA011, "ColorSpace"), (0xA012, "SmartRange"), (0xA013, "ExposureBracketValue"), (0xA014, "ISO"),
        (0xA018, "ExposureTime"), (0xA019, "FNumber"), (0xA01A, "FocalLengthIn35mmFormat"), (0xA020, "EncryptionKey"),
        (0xA021, "WB_RGGBLevelsUncorrected"), (0xA022, "WB_RGGBLevelsAuto"), (0xA023, "WB_RGGBLevelsIlluminator1"),
        (0xA024, "WB_RGGBLevelsIlluminator2"), (0xA028, "WB_RGGBLevelsBlack"), (0xA030, "ColorMatrix"),
        (0xA031, "ColorMatrixSRGB"), (0xA032, "ColorMatrixAdobeRGB"), (0xA040, "ToneCurve1"), (0xA041, "ToneCurve2"),
        (0xA042, "ToneCurve3"), (0xA043, "ToneCurve4"),
    ],
    arrays: &[],
    subs: &[],
};

/// Makers whose notes we read by structure but whose tags we don't name.
pub static OTHER: Maker = Maker { name: "", tags: &[], arrays: &[], subs: &[] };

fn le_of(b: &[u8]) -> Option<bool> {
    match b {
        [b'I', b'I'] => Some(true),
        [b'M', b'M'] => Some(false),
        _ => None,
    }
}

/// Finds the maker note's format. `mn` is its position and length in `d`; `make` the EXIF Make; `tiff_le` the TIFF's byte order.
pub fn detect(d: &[u8], mn: usize, len: usize, make: &str, tiff_le: bool) -> Option<Found> {
    let end = mn.checked_add(len)?.min(d.len());
    if end <= mn + 2 {
        return None;
    }
    let b = &d[mn..end];
    let m = make.trim().to_lowercase();
    let mk = |maker: &'static Maker, ifd: usize, base: usize, le: bool, how: &str, named: bool| {
        Some(Found { maker, ifd, base, le, how: how.to_string(), named })
    };
    if b.starts_with(b"Nikon\0\x02") && b.len() > 18 {
        // Type 3: an inner TIFF header at 10.
        let t = mn + 10;
        let le = le_of(&d[t..t + 2])?;
        let off = if le { u32::from_le_bytes(d[t + 4..t + 8].try_into().ok()?) } else { u32::from_be_bytes(d[t + 4..t + 8].try_into().ok()?) };
        return mk(&NIKON, t + off as usize, t, le, "Nikon type 3 (own TIFF header, offsets from it)", true);
    }
    if b.starts_with(b"Nikon\0\x01") {
        return mk(&NIKON_OLD, mn + 8, 0, tiff_le, "Nikon type 1 (8-byte header, offsets from the EXIF start)", true);
    }
    if b.starts_with(b"OLYMPUS\0") && b.len() > 14 {
        let le = le_of(&b[8..10])?;
        return mk(&OLYMPUS, mn + 12, mn, le, "Olympus (12-byte header, offsets from the maker note)", true);
    }
    if b.starts_with(b"OM SYSTEM\0") && b.len() > 18 {
        let le = le_of(&b[12..14])?;
        return mk(&OLYMPUS, mn + 16, mn, le, "OM System (16-byte header, offsets from the maker note)", true);
    }
    if b.starts_with(b"OLYMP\0") {
        return mk(&OLYMPUS, mn + 8, 0, tiff_le, "Olympus, old (8-byte header, offsets from the EXIF start)", true);
    }
    if b.starts_with(b"FUJIFILM") && b.len() > 12 {
        let off = u32::from_le_bytes(b[8..12].try_into().ok()?) as usize;
        return mk(&FUJIFILM, mn + off, mn, true, "Fujifilm (little-endian, offsets from the maker note)", true);
    }
    if b.starts_with(b"SONY DSC \0\0\0") || b.starts_with(b"SONY CAM \0\0\0") || b.starts_with(b"SONY MOBILE\0") {
        return mk(&SONY, mn + 12, 0, tiff_le, "Sony (12-byte header, offsets from the EXIF start)", true);
    }
    if b.starts_with(b"Panasonic\0\0\0") {
        return mk(&PANASONIC, mn + 12, 0, tiff_le, "Panasonic (12-byte header, offsets from the EXIF start)", true);
    }
    if b.starts_with(b"AOC\0") && b.len() > 8 {
        let le = le_of(&b[4..6])?;
        return mk(&PENTAX, mn + 6, 0, le, "Pentax (AOC header, offsets from the EXIF start)", true);
    }
    if b.starts_with(b"PENTAX \0") && b.len() > 12 {
        let le = le_of(&b[8..10])?;
        return mk(&PENTAX, mn + 10, mn, le, "Pentax (PENTAX header, offsets from the maker note)", true);
    }
    if b.starts_with(b"Apple iOS\0") && b.len() > 16 {
        let le = le_of(&b[12..14])?;
        return mk(&APPLE, mn + 14, mn, le, "Apple (14-byte header, offsets from the maker note)", true);
    }
    // Makers with no header: the IFD starts at the note, offsets count from the EXIF start.
    let headerless: Option<(&'static Maker, &str)> = if m.starts_with("canon") {
        Some((&CANON, "Canon (no header, offsets from the EXIF start)"))
    } else if m.starts_with("nikon") {
        Some((&NIKON_OLD, "Nikon type 2 (no header, offsets from the EXIF start)"))
    } else if m.starts_with("sony") {
        Some((&SONY, "Sony (no header, offsets from the EXIF start)"))
    } else if m.starts_with("samsung") {
        Some((&SAMSUNG, "Samsung (no header, offsets from the EXIF start)"))
    } else if m.starts_with("panasonic") {
        Some((&PANASONIC, "Panasonic (no header, offsets from the EXIF start)"))
    } else if m.starts_with("pentax") || m.starts_with("asahi") {
        Some((&PENTAX, "Pentax (no header, offsets from the EXIF start)"))
    } else if m.starts_with("olympus") || m.starts_with("om digital") || m.starts_with("om system") {
        Some((&OLYMPUS, "Olympus (no header, offsets from the EXIF start)"))
    } else {
        None
    };
    if let Some((maker, how)) = headerless
        && plausible(d, mn, mn, 0, tiff_le)
    {
        return mk(maker, mn, 0, tiff_le, how, true);
    }
    // Any other maker: look for an IFD after a short header, counting from either place.
    for hdr in [0usize, 6, 8, 10, 12, 14, 16, 18, 20, 24] {
        for base in [0, mn] {
            for le in [tiff_le, !tiff_le] {
                if plausible(d, mn + hdr, end, base, le) {
                    let how = format!("not named: IFD {hdr} bytes in, offsets from the {}", if base == 0 { "EXIF start" } else { "maker note" });
                    return mk(&OTHER, mn + hdr, base, le, &how, false);
                }
            }
        }
    }
    None
}

/// Whether an IFD of plausible entries sits at `off`.
fn plausible(d: &[u8], off: usize, limit: usize, base: usize, le: bool) -> bool {
    let u16at = |o: usize| d.get(o..o + 2).map(|b| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) });
    let u32at = |o: usize| d.get(o..o + 4).map(|b| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) });
    let _ = limit;
    let Some(n) = u16at(off) else { return false };
    let n = n as usize;
    if n == 0 || n > 500 || off + 2 + n * 12 > d.len() {
        return false;
    }
    let mut good = 0;
    for i in 0..n {
        let e = off + 2 + i * 12;
        let (Some(t), Some(c)) = (u16at(e + 2), u32at(e + 4)) else { return false };
        let size = match t {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return false,
        } as u64
            * c as u64;
        if size > 4 {
            match u32at(e + 8) {
                Some(o) if (base as u64 + o as u64 + size) <= d.len() as u64 => good += 1,
                _ => return false,
            }
        } else {
            good += 1;
        }
    }
    good == n
}

// ---- settings in words ----

/// A setting's number looked up in a list of (number, words).
fn pick(list: &[(i64, &str)], v: i64) -> Option<String> {
    list.iter().find(|(n, _)| *n == v).map(|(_, w)| (*w).to_string())
}

/// What a number inside one of a maker's arrays stands for, where it's a setting with publicly documented values.
/// `index` is the position in the array (Canon's camera settings, shot info and focal length).
pub fn array_value_name(maker: &str, tag: u16, index: usize, v: i64) -> Option<String> {
    if maker != "Canon" {
        return None;
    }
    // Canon's numbers are 16-bit and signed in the arrays; -1 is "not applicable".
    let v = if v > 32767 && v < 65536 { v - 65536 } else { v };
    match (tag, index) {
        (0x1, 1) => pick(&[(1, "Macro"), (2, "Normal")], v),
        (0x1, 2) => Some(if v == 0 { "Off".to_string() } else { format!("{} s", (v & 0xFFF) as f64 / 10.0) }),
        (0x1, 3) => pick(&[(-1, "n/a"), (1, "Economy"), (2, "Normal"), (3, "Fine"), (4, "RAW"), (5, "Superfine"), (7, "CRAW"), (130, "Normal Movie"), (131, "Movie (2)")], v),
        (0x1, 4) => pick(&[(-1, "n/a"), (0, "Off"), (1, "Auto"), (2, "On"), (3, "Red-eye reduction"), (4, "Slow-sync"), (5, "Red-eye reduction (Auto)"), (6, "Red-eye reduction (On)"), (16, "External flash")], v),
        (0x1, 5) => pick(&[(0, "Single"), (1, "Continuous"), (2, "Movie"), (3, "Continuous, speed priority"), (4, "Continuous, low"), (5, "Continuous, high"), (6, "Silent single"), (9, "Single, silent"), (10, "Continuous, silent")], v),
        (0x1, 7) => pick(&[(0, "One-shot AF"), (1, "AI Servo AF"), (2, "AI Focus AF"), (3, "Manual focus"), (4, "Single"), (5, "Continuous"), (6, "Manual focus"), (16, "Pan focus"), (256, "AF + MF"), (512, "Movie snap focus"), (519, "Movie servo AF")], v),
        (0x1, 9) => pick(&[(1, "JPEG"), (2, "CRW+THM"), (3, "AVI+THM"), (4, "TIF"), (5, "TIF+JPEG"), (6, "CR2"), (7, "CR2+JPEG"), (9, "MOV"), (10, "MP4"), (11, "CRM"), (12, "CR3"), (13, "CR3+JPEG"), (14, "HIF"), (15, "CRM")], v),
        (0x1, 11) => pick(&[(0, "Full auto"), (1, "Manual"), (2, "Landscape"), (3, "Fast shutter"), (4, "Slow shutter"), (5, "Night"), (6, "Gray scale"), (7, "Sepia"), (8, "Portrait"), (9, "Sports"), (10, "Macro"), (11, "Black & white"), (12, "Pan focus"), (13, "Vivid"), (14, "Neutral"), (15, "Flash off"), (16, "Long shutter"), (17, "Super macro"), (18, "Foliage"), (19, "Indoor"), (20, "Fireworks"), (21, "Beach"), (22, "Underwater"), (23, "Snow"), (24, "Kids & pets"), (25, "Night snapshot"), (26, "Digital macro"), (27, "My colors"), (28, "Movie snap"), (29, "Super macro 2"), (30, "Color accent"), (31, "Color swap"), (32, "Aquarium"), (33, "ISO 3200"), (34, "ISO 6400"), (35, "Creative filter"), (36, "Highlight"), (37, "Snow"), (38, "Smooth skin")], v),
        (0x1, 12) => pick(&[(0, "None"), (1, "2x"), (2, "4x"), (3, "Other")], v),
        (0x1, 17) => pick(&[(0, "Default"), (1, "Spot"), (2, "Average"), (3, "Evaluative"), (4, "Partial"), (5, "Center-weighted average")], v),
        (0x1, 18) => pick(&[(0, "Manual"), (1, "Auto"), (2, "Not known"), (3, "Macro"), (4, "Very close"), (5, "Close"), (6, "Middle range"), (7, "Far range"), (8, "Pan focus"), (9, "Super macro"), (10, "Infinity")], v),
        (0x1, 20) => pick(&[(0, "Easy"), (1, "Program AE"), (2, "Shutter speed priority AE"), (3, "Aperture-priority AE"), (4, "Manual"), (5, "Depth-of-field AE"), (6, "M-Dep"), (7, "Bulb"), (8, "Flexible-priority AE")], v),
        (0x1, 28) => pick(&[(0, "Did not fire"), (1, "Fired")], v),
        (0x1, 34) => pick(&[(0, "Off"), (1, "On"), (2, "Shot only"), (3, "Panning"), (4, "Dynamic"), (256, "Off (2)"), (257, "On (2)"), (258, "Shot only (2)"), (259, "Panning (2)"), (260, "Dynamic (2)")], v),
        (0x2, 0) => pick(&[(1, "Fixed"), (2, "Zoom")], v),
        (0x4, 7) => pick(&[(0, "Auto"), (1, "Daylight"), (2, "Cloudy"), (3, "Tungsten"), (4, "Fluorescent"), (5, "Flash"), (6, "Custom"), (7, "Black & white"), (8, "Shade"), (9, "Manual temperature (Kelvin)"), (10, "PC set 1"), (11, "PC set 2"), (12, "PC set 3"), (14, "Daylight fluorescent"), (15, "Custom 1"), (16, "Custom 2"), (17, "Underwater"), (18, "Custom 3"), (19, "Custom 4"), (20, "PC set 4"), (21, "PC set 5"), (23, "Auto (ambience priority)")], v),
        (0x4, 8) => pick(&[(0, "Off"), (1, "On")], v),
        _ => None,
    }
}

/// What a maker's single value (a number, or a few) stands for, where the setting's values are publicly documented.
pub fn value_name(maker: &str, tag: u16, values: &[i64]) -> Option<String> {
    let v = *values.first()?;
    if values.len() != 1 {
        return None;
    }
    match (maker, tag) {
        ("Sony", 0x2008) => pick(&[(0, "Off"), (1, "On"), (65535, "n/a")], v),
        ("Sony", 0x2009) => pick(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High"), (256, "Auto"), (65535, "n/a")], v),
        ("Sony", 0xB047) => pick(&[(0, "Normal"), (1, "Fine"), (2, "Extra fine"), (65535, "n/a")], v),
        ("Sony", 0xB049) => pick(&[(0, "Normal"), (2, "Burst"), (5, "Exposure bracketing"), (6, "White balance bracketing"), (65535, "n/a")], v),
        ("Sony", 0xB040) => pick(&[(0, "Off"), (1, "On"), (2, "Close focus"), (65535, "n/a")], v),
        ("Sony", 0xB025) => pick(&[(0, "Off"), (1, "Standard"), (2, "Advanced auto"), (3, "Auto"), (8, "Advanced level (manual)"), (9, "Advanced level (auto)")], v),
        ("Nikon", 0x1E) => pick(&[(1, "sRGB"), (2, "Adobe RGB")], v),
        ("Nikon", 0x22) => pick(&[(0, "Off"), (1, "Low"), (3, "Normal"), (5, "High"), (7, "Extra high"), (65535, "Auto")], v),
        ("Nikon", 0x34) => pick(&[(0, "Mechanical"), (16, "Electronic"), (48, "Electronic front curtain"), (64, "Electronic (movie)"), (80, "Auto (mechanical)"), (81, "Auto (electronic front curtain)"), (96, "Electronic (high speed)")], v),
        ("Nikon", 0x87) => pick(&[(0, "Did not fire"), (1, "Fired, manual"), (7, "Fired, external"), (8, "Fired, commander mode"), (9, "Fired, TTL mode")], v),
        ("Nikon", 0x89) => {
            const BITS: [&str; 8] = ["Continuous", "Delay", "PC control", "Exposure bracketing", "Auto ISO", "White balance bracketing", "IR control", "D-Lighting bracketing"];
            let set: Vec<&str> = BITS.iter().enumerate().filter(|(i, _)| v & (1 << i) != 0).map(|(_, w)| *w).collect();
            Some(if set.is_empty() { "Single frame".to_string() } else { set.join(", ") })
        }
        ("Nikon", 0x93) => pick(&[(1, "Lossy (type 1)"), (2, "Uncompressed"), (3, "Lossless"), (4, "Lossy (type 2)"), (5, "Striped packed 12 bit"), (6, "Uncompressed (reduced to 12 bit)"), (7, "Unpacked 12 bit"), (8, "Small"), (9, "Packed 12 bit"), (10, "Packed 14 bit")], v),
        ("Nikon", 0xB1) => pick(&[(0, "Off"), (1, "Minimal"), (2, "Low"), (4, "Normal"), (6, "High")], v),
        ("Fujifilm", 0x1021) => pick(&[(0, "Auto"), (1, "Manual"), (65535, "Movie")], v),
        ("Fujifilm", 0x1022) => pick(&[(0, "No"), (1, "Single point"), (256, "Zone"), (512, "Wide / tracking")], v),
        ("Fujifilm", 0x1030) => pick(&[(0, "Off"), (1, "On")], v),
        ("Fujifilm", 0x1031) => pick(&[(0, "Auto"), (1, "Portrait"), (2, "Landscape"), (3, "Macro"), (4, "Sports"), (5, "Night scene"), (6, "Program AE"), (7, "Natural light"), (8, "Anti-blur"), (9, "Beach & snow"), (10, "Sunset"), (11, "Museum"), (12, "Party"), (13, "Flower"), (14, "Text"), (15, "Natural light & flash"), (16, "Beach"), (17, "Snow"), (18, "Fireworks"), (19, "Underwater"), (22, "Panorama"), (48, "HDR"), (256, "Aperture-priority AE"), (512, "Shutter speed priority AE"), (768, "Manual")], v),
        ("Fujifilm", 0x1050) => pick(&[(0, "Mechanical"), (1, "Electronic"), (2, "Electronic (long shutter speed)"), (3, "Electronic front curtain")], v),
        ("Fujifilm", 0x1400) => pick(&[(1, "Standard"), (3, "Wide")], v),
        ("Fujifilm", 0x1401) => pick(&[(0, "F0 / Standard (Provia)"), (256, "F1 / Studio portrait"), (272, "F1a / Studio portrait enhanced saturation"), (288, "F1b / Studio portrait smooth skin tone (Astia)"), (304, "F1c / Studio portrait increased sharpness"), (512, "F2 / Fujichrome (Velvia)"), (768, "F3 / Studio portrait ex"), (1024, "F4 / Velvia"), (1280, "Pro Neg. Std"), (1281, "Pro Neg. Hi"), (1536, "Classic Chrome"), (1792, "Eterna"), (2048, "Classic Negative"), (2304, "Eterna Bleach Bypass")], v),
        ("Olympus / OM System", 0x202) => pick(&[(0, "Normal"), (1, "Macro"), (2, "Super macro")], v),
        ("Olympus / OM System", 0x203) => pick(&[(0, "Off"), (1, "On")], v),
        ("Panasonic", 0x7) => pick(&[(1, "Auto"), (2, "Daylight"), (3, "Cloudy"), (4, "Incandescent"), (5, "Manual"), (8, "Flash"), (10, "Black & white"), (11, "Manual 2"), (12, "Shade"), (13, "Kelvin")], v),
        _ => None,
    }
}
