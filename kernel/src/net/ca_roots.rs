//! Raízes confiáveis embutidas — GERADO por scripts/gen_ca_bundle.py, não edite à mão.

pub static ROOTS: &[&[u8]] = &[
    // ISRG_Root_X1 (sha256 96bcec06264976f37460779acf28c5a7cfe8a3c0aae11a8ffcee05c0bddf08c6)
    include_bytes!("../../assets/certs/isrg_root_x1.der"),
    // ISRG_Root_X2 (sha256 69729b8e15a86efc177a57afb7171dfc64add28c2fca8cf1507e34453ccb1470)
    include_bytes!("../../assets/certs/isrg_root_x2.der"),
    // USERTrust_ECC_Certification_Authority (sha256 4ff460d54b9c86dabfbcfc5712e0400d2bed3fbc4d4fbdaa86e06adcd2a9ad7a)
    include_bytes!("../../assets/certs/usertrust_ecc_certification_authority.der"),
    // USERTrust_RSA_Certification_Authority (sha256 e793c9b02fd8aa13e21c31228accb08119643b749c898964b1746d46c3d4cbd2)
    include_bytes!("../../assets/certs/usertrust_rsa_certification_authority.der"),
    // DigiCert_Global_Root_G2 (sha256 cb3ccbb76031e5e0138f8dd39a23f9de47ffc35e43c1144cea27d46a5ab1cb5f)
    include_bytes!("../../assets/certs/digicert_global_root_g2.der"),
    // DigiCert_Global_Root_G3 (sha256 31ad6648f8104138c738f39ea4320133393e3a18cc02296ef97c2ac9ef6731d0)
    include_bytes!("../../assets/certs/digicert_global_root_g3.der"),
    // GTS_Root_R1 (sha256 d947432abde7b7fa90fc2e6b59101b1280e0e1c7e4e40fa3c6887fff57a7f4cf)
    include_bytes!("../../assets/certs/gts_root_r1.der"),
    // GTS_Root_R3 (sha256 34d8a73ee208d9bcdb0d956520934b4e40e69482596e8b6f73c8426b010a6f48)
    include_bytes!("../../assets/certs/gts_root_r3.der"),
    // GTS_Root_R4 (sha256 349dfa4058c5e263123b398ae795573c4e1313c83fe68f93556cd5e8031b3c7d)
    include_bytes!("../../assets/certs/gts_root_r4.der"),
    // Amazon_Root_CA_1 (sha256 8ecde6884f3d87b1125ba31ac3fcb13d7016de7f57cc904fe1cb97c6ae98196e)
    include_bytes!("../../assets/certs/amazon_root_ca_1.der"),
    // Amazon_Root_CA_3 (sha256 18ce6cfe7bf14e60b2e347b8dfe868cb31d02ebb3ada271569f50343b46db3a4)
    include_bytes!("../../assets/certs/amazon_root_ca_3.der"),
    // GlobalSign_Root_CA_-_R3 (sha256 cbb522d7b7f127ad6a0113865bdf1cd4102e7d0759af635a7cf4720dc963c53b)
    include_bytes!("../../assets/certs/globalsign_root_ca_r3.der"),
    // GlobalSign_ECC_Root_CA_-_R5 (sha256 179fbc148a3dd00fd24ea13458cc43bfa7f59c8182d783a513f6ebec100c8924)
    include_bytes!("../../assets/certs/globalsign_ecc_root_ca_r5.der"),
    // Microsoft_RSA_Root_Certificate_Authority_2017 (sha256 c741f70f4b2a8d88bf2e71c14122ef53ef10eba0cfa5e64cfa20f418853073e0)
    include_bytes!("../../assets/certs/microsoft_rsa_root_certificate_authority_2017.der"),
    // Microsoft_ECC_Root_Certificate_Authority_2017 (sha256 358df39d764af9e1b766e9c972df352ee15cfac227af6ad1d70e8e4a6edcba02)
    include_bytes!("../../assets/certs/microsoft_ecc_root_certificate_authority_2017.der"),
    // Go_Daddy_Root_Certificate_Authority_-_G2 (sha256 45140b3247eb9cc8c5b4f0d7b53091f73292089e6e5a63e2749dd3aca9198eda)
    include_bytes!("../../assets/certs/go_daddy_root_certificate_authority_g2.der"),
    // Starfield_Root_Certificate_Authority_-_G2 (sha256 2ce1cb0bf9d2f9e102993fbe215152c3b2dd0cabde1c68e5319b839154dbb7f5)
    include_bytes!("../../assets/certs/starfield_root_certificate_authority_g2.der"),
];
