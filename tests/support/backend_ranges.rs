use super::*;

#[test]
fn range_calls_pass_integer_arguments_and_preserve_index_dispatch() {
    returns_parts(
        &[
            "struct Data{new(){}fn index(self: read,pos:usize)i64{return 7;}fn range(self: read,start:i64,end:i64)i64{return end-start;}}",
            "fn main()i64{let data=Data::new();let i=data[1];let count=data[2..6];return i+count;}",
        ],
        11,
    );
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:u8,end:u8)u8{return end-start;}}",
            "fn main()u8{let data=Data::new();return data[2..6];}",
        ],
        4,
    );
    returns_parts(
        &[
            "struct Data{new(){}#(type:I is i64|u8)fn range(self: read,start:I,end:I)I{return end-start;}}",
            "fn main()i64{let data=Data::new();return data[2..6];}",
        ],
        4,
    );
}

#[test]
fn range_receiver_and_endpoints_evaluate_once_in_order() {
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:i64,end:i64)i64{return start*10+end;}}",
            "fn make(n:i64)Data{n=n*10+1;return Data::new();}",
            "fn endpoint(n:i64)i64{n=n*10+2;let value=n;return value;}",
            "fn main()i64{let n=0;let result=make(n)[endpoint(n)..endpoint(n)];return n;}",
        ],
        122,
    );
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:i64,end:i64){start+=end;}}",
            "fn main()i64{let data=Data::new();let start=1;let end=3;data[start..end];return start;}",
        ],
        4,
    );
}

#[test]
fn range_results_preserve_existing_component_storage_and_restitution() {
    returns_parts(
        &[
            "struct Part{value:i64;new(value:i64){self.value=value;}}",
            "struct Data{part:Part;new(){self.part=Part::new(4);}fn range(self,start:i64,end:i64)Part{return self.part;}}",
            "fn main()i64{let data=Data::new();{let part:=data[0..1];part.value=9;}let result=data.part.value;return result;}",
        ],
        9,
    );
}

#[test]
fn range_calls_work_with_let_conditions_and_question_propagation() {
    returns_parts(
        &[
            "enum Maybe{Value(i64),#(?)Empty}",
            "struct Data{value:i64;new(){self.value=0;}fn range(self,start:i64,end:i64)Maybe{if self.value<end{self.value+=1;let value=self.value;return Maybe::Value(value);}return Maybe::Empty;}}",
            "fn main()i64{let data=Data::new();let sum=0;while let value=data[0..3]{sum+=value;}if let value=data[0..4]{sum+=value;}return sum;}",
        ],
        10,
    );
    returns_parts(
        &[
            "enum Maybe{Value(i64),#(?)Empty}",
            "struct Data{new(){}fn range(self: read,start:i64,end:i64)Maybe{return Maybe::Value(end-start);}}",
            "fn read(data:Data)Maybe{let n=data[2..6]?;return Maybe::Value(n+1);}",
            "fn main()i64{let data=Data::new();let n=0;if let value=read(data){n=value;}return n;}",
        ],
        5,
    );
}

#[test]
fn chained_range_calls_keep_one_source_owner_and_restitution_destination() {
    returns_parts(
        &[
            "struct Data{value:i64;new(){self.value=1;}fn range(self,start:i64,end:i64)Data{return self;}}",
            "fn main()i64{let data=Data::new();{let part:=data[0..1][0..1];part.value=8;}let n=data.value;return n;}",
        ],
        8,
    );
}
