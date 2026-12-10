//! Classic QR wire payload and in-memory encoding. Never persist a grant.
use chrono::{DateTime,Utc};
use serde_json::Value;

fn text(v:&Value,key:&str,limit:usize)->bool{
    v[key].as_str().is_some_and(|s|!s.trim().is_empty()&&s.len()<=limit&&!s.chars().any(char::is_control))
}
pub fn valid_grant(v:&Value)->bool{
    let Some(object)=v.as_object() else{return false;};
    let known=["v","pairingId","endpoint","runtimeId","hostName","pairingSecret","endpointNetwork","serverCertificateSha256","serverPublicKeyB64","expiresAt"];
    object.keys().all(|key|known.contains(&key.as_str()))
        && v["v"].as_u64().is_some_and(|v|v>0)
        && v["pairingId"].as_str().is_some_and(|s|uuid::Uuid::parse_str(s).is_ok())
        && text(v,"runtimeId",128)&&text(v,"hostName",256)&&text(v,"pairingSecret",512)
        && text(v,"endpoint",512)
        && v["endpoint"].as_str().and_then(|s|url::Url::parse(s).ok()).is_some_and(|url|matches!(url.scheme(),"ws"|"wss")&&url.host().is_some()&&url.username().is_empty()&&url.password().is_none()&&url.fragment().is_none())
        && v["expiresAt"].as_str().and_then(|s|DateTime::parse_from_rfc3339(s).ok()).is_some_and(|d|d>Utc::now())
        && (v["endpointNetwork"].is_null()||text(v,"endpointNetwork",64))
        && (v["serverPublicKeyB64"].is_null()||text(v,"serverPublicKeyB64",512))
        && (v["serverCertificateSha256"].is_null()||v["serverCertificateSha256"].as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())))
        && (v["endpointNetwork"]!="lan" || (v["serverCertificateSha256"].is_string()&&v["endpoint"].as_str().is_some_and(|s|s.starts_with("wss://"))))
}

// Deliberately not Debug or Serialize: the only copyable string is the
// user-requested, in-memory Classic JSON payload.
pub struct PairingGrant{
    pub id:String,
    pub endpoint:String,
    pub expiry:DateTime<Utc>,
    payload:String,
    pub width:usize,
    pub dark_runs:Vec<Vec<(usize,usize)>>,
}
impl PairingGrant{
    pub fn from_wire(v:Value)->std::io::Result<Self>{
        if !valid_grant(&v){return Err(std::io::Error::other("Invalid local pairing grant"));}
        let payload=serde_json::to_string(&v).map_err(|_|std::io::Error::other("Invalid pairing JSON"))?;
        let qr=qrcode::QrCode::with_error_correction_level(payload.as_bytes(),qrcode::EcLevel::M)
            .map_err(|_|std::io::Error::other("Pairing QR too large"))?;
        let width=qr.width();
        let colors=qr.to_colors();
        let dark_runs=colors.chunks_exact(width).map(|row|{
            let mut runs=Vec::new();
            let mut x=0;
            while x<row.len(){
                if row[x]==qrcode::Color::Light{x+=1;continue;}
                let start=x;
                while x<row.len()&&row[x]==qrcode::Color::Dark{x+=1;}
                runs.push((start,x-start));
            }
            runs
        }).collect();
        Ok(Self{id:v["pairingId"].as_str().unwrap().to_owned(),endpoint:v["endpoint"].as_str().unwrap().to_owned(),
            expiry:DateTime::parse_from_rfc3339(v["expiresAt"].as_str().unwrap()).unwrap().with_timezone(&Utc),
            payload,width,dark_runs})
    }
    pub fn remaining_seconds(&self)->i64{(self.expiry-Utc::now()).num_seconds().max(0)}
    pub fn payload(&self)->Option<&str>{(self.expiry>Utc::now()).then_some(self.payload.as_str())}
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Value{
        serde_json::json!({"v":1,"pairingId":"10000000-0000-4000-8000-000000000001","runtimeId":"runtime-fixture","hostName":"Test host","endpoint":"wss://192.168.1.2:6768","pairingSecret":"fixture-only","endpointNetwork":"lan","serverCertificateSha256":"a".repeat(64),"serverPublicKeyB64":null,"expiresAt":(Utc::now()+chrono::Duration::minutes(10)).to_rfc3339()})
    }
    #[test]
    fn pairing_qr_preserves_exact_classic_wire_json(){
        let v=fixture();
        let grant=PairingGrant::from_wire(v.clone()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(grant.payload().unwrap()).unwrap(),v);
        let qr=qrcode::QrCode::with_error_correction_level(grant.payload().unwrap().as_bytes(),qrcode::EcLevel::M).unwrap();
        let mut bits=vec![qrcode::Color::Light;grant.width*grant.width];
        for (y,runs) in grant.dark_runs.iter().enumerate(){for &(x,len) in runs{for i in x..x+len{bits[y*grant.width+i]=qrcode::Color::Dark;}}}
        assert_eq!(bits,qr.to_colors());
    }
    #[test]
    fn refuses_expired_lan_without_pin_or_unknown_fields(){
        let mut v=fixture();v["serverCertificateSha256"]=Value::Null;assert!(!valid_grant(&v));
        let mut v=fixture();v["expiresAt"]=serde_json::json!("2020-01-01T00:00:00Z");assert!(!valid_grant(&v));
        let mut v=fixture();v["accessToken"]=serde_json::json!("fixture");assert!(!valid_grant(&v));
    }
}
